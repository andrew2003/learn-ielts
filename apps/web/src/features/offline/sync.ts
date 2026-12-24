import { ApiError, NetworkError } from "../../api/errors";
import type { ApiClient } from "../../api/client";
import type { SyncOp, SyncResult } from "../../api/sync";
import { uuidv7 } from "../../api/uuid";
import type { Card, SyncReviewsResult } from "../../api/vocabulary";
import { flushOutbox } from "../vocab/outbox";
import { dropAudio, storeAudio } from "./audio";
import { applyOp, fieldRevision, fieldValue, withoutLinks } from "./cards";
import { write, writeWhile } from "./db";
import type { Tx } from "./db";
import { offlineEnv } from "./env";
import {
  aliasIn,
  cardIn,
  packIn,
  prefixOf,
  queueIn,
  readConflicts,
  readPack,
  readQueue,
  userKey,
} from "./store";
import type { Conflict, Queued, QueueEntry } from "./store";

export type SyncApi = Pick<
  ApiClient,
  "pushSyncChanges" | "getSyncChanges" | "getServerCard" | "syncReviews"
>;

export interface SyncReport {
  /** Reviews that left the outbox. */
  reviews: number;
  /** A change is dated in the future by the clock of this device. */
  clock: boolean;
}

const MAX_OPS = 200;
/** Below the server's limit of 512 KB, with room for the rest of the body. */
const MAX_BYTES = 500_000;

const running = new Map<string, Promise<SyncReport>>();
const again = new Set<string>();
const epochs = new Map<string, number>();

/** Nothing that is still on its way may write for this learner any more. */
export function stopSync(userId: string): void {
  epochs.set(userId, (epochs.get(userId) ?? 0) + 1);
}

/** True until `stopSync` is called for this learner. */
export function until(userId: string): () => boolean {
  const epoch = epochs.get(userId) ?? 0;
  return () => (epochs.get(userId) ?? 0) === epoch;
}

/** Tests call this between cases. */
export function resetSync(): void {
  running.clear();
  again.clear();
}

const bytes = (ops: readonly Queued[]): number =>
  new TextEncoder().encode(JSON.stringify(ops.map((entry) => entry.op))).length;

/** Card changes keep their order; the answers of one topic travel in one call. */
function toBatches(queue: readonly Queued[]): Queued[][] {
  const units: Queued[][] = [];
  const topics = new Map<string, Queued[]>();
  for (const entry of queue) {
    if (entry.op.op === "grammar_answer") {
      const topic = entry.topic ?? "";
      topics.set(topic, [...(topics.get(topic) ?? []), entry]);
    } else {
      units.push([entry]);
    }
  }
  for (const answers of topics.values()) {
    for (let from = 0; from < answers.length; from += MAX_OPS) {
      units.push(answers.slice(from, from + MAX_OPS));
    }
  }
  const batches: Queued[][] = [];
  let size = 0;
  for (const unit of units) {
    const last = batches.at(-1);
    const added = bytes(unit);
    if (last === undefined || last.length + unit.length > MAX_OPS || size + added > MAX_BYTES) {
      batches.push([...unit]);
      size = added;
    } else {
      last.push(...unit);
      size += added;
    }
  }
  return batches;
}

/** Stored before the send: from now on the server may hold these ops. */
function markAttempted(batch: readonly Queued[]): Promise<Queued[]> {
  return write(async (tx) => {
    const marked: Queued[] = [];
    for (const { key } of batch) {
      const held = (await tx.get("queue", key)) as QueueEntry | undefined;
      if (held !== undefined) {
        const next = { ...held, attempted: true, future: false };
        await tx.put("queue", key, next);
        marked.push({ ...next, key });
      }
    }
    return marked;
  });
}

const cardOf = (op: SyncOp): string | null => (op.op === "grammar_answer" ? null : op.card_id);

async function saveConflict(
  tx: Tx,
  userId: string,
  op: SyncOp,
  label: string,
  conflict: SyncResult["conflicts"][number],
): Promise<void> {
  const cardId = conflict.card_id;
  const opId = op.op_id;
  const key = (...parts: string[]) => userKey(userId, "card", cardId, ...parts);
  const put = (at: string, record: Conflict) => tx.put("conflicts", at, record);
  if (op.op === "card_delete") {
    await put(key("delete"), { kind: "delete_refused", opId, label, cardId });
    return;
  }
  if (op.op !== "card_edit") {
    return;
  }
  const mine = (field: string) => op.edits.find((edit) => edit.field === field)?.value ?? null;
  if (conflict.kind === "deleted_but_edited") {
    const old = (await tx.get("conflicts", key("deleted"))) as Conflict | undefined;
    const before = old?.kind === "edit_of_deleted" ? old.mine : [];
    await put(key("deleted"), {
      kind: "edit_of_deleted",
      opId,
      label,
      cardId,
      mine: [
        ...before.filter((item) => op.edits.every((edit) => edit.field !== item.field)),
        ...op.edits.map((edit) => ({ field: edit.field, value: edit.value ?? null })),
      ],
    });
  }
  // Values the server did not take, also when the edit brought the card back.
  for (const { field, current_revision: currentRevision } of conflict.fields) {
    await put(key("field", field), {
      kind: "field",
      opId,
      label,
      cardId,
      field,
      mine: mine(field),
      currentRevision,
    });
  }
}

const createWaits = (waiting: readonly Queued[], cardId: string): boolean =>
  waiting.some(({ op }) => op.op === "card_create" && op.card_id === cardId);

/** Removes what the server took and keeps a note of what needs the learner. */
async function settle(
  userId: string,
  sent: readonly Queued[],
  result: SyncResult,
  alive: () => boolean,
): Promise<string[]> {
  const done = new Set([...result.applied, ...result.duplicates]);
  const refused = new Map(result.rejected.map((item) => [item.op_id, item.code]));
  const settled = await writeWhile(alive, async (tx) => {
    const touched: string[] = [];
    const ours = new Map<string, Queued>();
    for (const entry of sent) {
      const { key } = entry;
      const held = (await tx.get("queue", key)) as QueueEntry | undefined;
      // Another tab settled this op, and its place may hold a newer change by now.
      if (held?.op.op_id !== entry.op.op_id) {
        continue;
      }
      ours.set(entry.op.op_id, entry);
      const code = refused.get(entry.op.op_id);
      const cardId = cardOf(entry.op);
      if (code === "FUTURE_TIME") {
        await tx.put("queue", key, { ...held, future: true });
      } else if (
        code === "NOT_FOUND" &&
        cardId !== null &&
        createWaits(await queueIn(tx, userId), cardId)
      ) {
        // The server gets to know the card with the create, so the change waits for it.
        continue;
      } else if (code !== undefined) {
        await tx.del("queue", key);
        const place = key.slice(prefixOf(userId).length);
        // Places are used again, so the id keeps this notice apart from an earlier one.
        await tx.put("conflicts", userKey(userId, place, entry.op.op_id, "rejected"), {
          kind: "rejected",
          opId: entry.op.op_id,
          label: entry.label,
          grammar: entry.op.op === "grammar_answer",
        } satisfies Conflict);
        if (cardId !== null) {
          touched.push(cardId);
        }
      } else if (done.has(entry.op.op_id)) {
        await tx.del("queue", key);
      }
    }
    for (const merge of result.merged.filter((item) => ours.has(item.op_id))) {
      await tx.del("cards", userKey(userId, merge.card_id));
      await tx.put("aliases", userKey(userId, merge.card_id), merge.merged_into);
      touched.push(merge.merged_into);
    }
    for (const conflict of result.conflicts) {
      const entry = ours.get(conflict.op_id);
      if (entry !== undefined) {
        await saveConflict(tx, userId, entry.op, entry.label, conflict);
        touched.push(conflict.card_id);
      }
    }
    return touched;
  });
  return settled ?? [];
}

const refusedBody = (error: unknown): boolean =>
  error instanceof ApiError && (error.status === 400 || error.status === 422);

interface Pushed {
  complete: boolean;
  touched: string[];
}

async function push(api: SyncApi, userId: string, alive: () => boolean): Promise<Pushed> {
  const batches = toBatches(await readQueue(userId));
  const touched: string[] = [];
  for (let at = 0; at < batches.length; at += 1) {
    if (!alive()) {
      return { complete: false, touched };
    }
    const batch = await markAttempted(batches[at] ?? []);
    const first = batch[0];
    if (first === undefined) {
      continue;
    }
    let result: SyncResult;
    try {
      result = await api.pushSyncChanges(
        batch.map((entry) => entry.op),
        new Date(offlineEnv.now()).toISOString(),
        uuidv7(),
      );
    } catch (error) {
      if (!refusedBody(error)) {
        return { complete: false, touched };
      }
      // One bad op must not hold back the others for ever.
      if (batch.length > 1) {
        batches.splice(at + 1, 0, ...batch.map((entry) => [entry]));
        continue;
      }
      result = {
        applied: [],
        duplicates: [],
        conflicts: [],
        merged: [],
        rejected: [{ op_id: first.op.op_id, code: "INVALID" }],
      };
    }
    if (!alive()) {
      return { complete: false, touched };
    }
    touched.push(...(await settle(userId, batch, result, alive)));
  }
  return { complete: true, touched };
}

/**
 * The server's card, null when it has none, with the changes of this device that still wait on
 * top. A card whose create waits is built from it.
 */
const withWaiting = (cardId: string, card: Card | null, waiting: readonly Queued[]): Card | null =>
  waiting
    .filter((entry) => cardOf(entry.op) === cardId)
    .reduce<Card | null>(
      (held, entry) => applyOp(held, entry.op),
      card === null ? null : withoutLinks(card),
    );

async function placeCard(tx: Tx, userId: string, cardId: string, card: Card | null): Promise<void> {
  if (card === null) {
    await tx.del("cards", userKey(userId, cardId));
  } else {
    await tx.put("cards", userKey(userId, cardId), card);
  }
}

const unresolved = (record: Conflict): boolean =>
  (record.kind === "field" && record.theirs === undefined) ||
  (record.kind === "edit_of_deleted" && record.alive === undefined);

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

/** Reads the server's copy of each card a send left in doubt, and completes the questions. */
async function refresh(
  api: SyncApi,
  userId: string,
  touched: readonly string[],
  alive: () => boolean,
): Promise<void> {
  const open = (await readConflicts(userId)).flatMap((record) =>
    unresolved(record) && "cardId" in record ? [record.cardId] : [],
  );
  for (const cardId of new Set([...touched, ...open])) {
    let server: Card | null;
    try {
      server = await api.getServerCard(cardId);
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 404)) {
        continue;
      }
      server = null;
    }
    if (!alive()) {
      return;
    }
    await writeWhile(alive, async (tx) => {
      const waiting = await queueIn(tx, userId);
      await placeCard(tx, userId, cardId, withWaiting(cardId, server, waiting));
      for (const row of await tx.list("conflicts", userKey(userId, "card", cardId, ""))) {
        const record = row.value as Conflict;
        if (record.kind === "edit_of_deleted") {
          await tx.put("conflicts", row.key, { ...record, alive: server !== null });
        } else if (server === null) {
          await tx.del("conflicts", row.key);
        } else if (record.kind === "field") {
          const theirs = fieldValue(server, record.field);
          if (same(theirs, record.mine)) {
            await tx.del("conflicts", row.key);
          } else {
            const currentRevision = fieldRevision(server, record.field);
            await tx.put("conflicts", row.key, { ...record, theirs, currentRevision });
          }
        }
      }
    });
  }
}

function applyDueDates(userId: string, states: SyncReviewsResult["states"]): Promise<void> {
  return write(async (tx) => {
    for (const state of states) {
      const cardId = (await aliasIn(tx, userId, state.card_id)) ?? state.card_id;
      const card = await cardIn(tx, userId, cardId);
      if (card !== null) {
        const memories = card.memories.map((held) =>
          held.memory === state.memory ? { ...held, due_at: state.due_at } : held,
        );
        await placeCard(tx, userId, cardId, { ...card, memories });
      }
    }
  });
}

/** Brings the downloaded cards up to what other devices changed. */
async function pull(api: SyncApi, userId: string, alive: () => boolean): Promise<void> {
  const pack = await readPack(userId);
  if (pack === null) {
    return;
  }
  let since = pack.cursor;
  const upserted: Card[] = [];
  try {
    for (;;) {
      const page = await api.getSyncChanges(since);
      if (!alive()) {
        return;
      }
      await write(async (tx) => {
        const held = await packIn(tx, userId);
        if (held === null) {
          return;
        }
        const waiting = await queueIn(tx, userId);
        const gone: string[] = [];
        for (const change of page.changes) {
          if (change.kind === "card_deleted") {
            gone.push(change.card_id);
            await placeCard(tx, userId, change.card_id, null);
          } else {
            await placeCard(
              tx,
              userId,
              change.card.id,
              withWaiting(change.card.id, change.card, waiting),
            );
            upserted.push(change.card);
          }
        }
        if (gone.length > 0) {
          await dropAudio(tx, userId, gone);
        }
        await tx.put("pack", prefixOf(userId), { ...held, cursor: page.next });
      });
      since = page.next;
      if (!page.has_more) {
        break;
      }
    }
  } catch (error) {
    // An open exam or a lost connection: the next round reads from the same place.
    if (error instanceof ApiError || error instanceof NetworkError) {
      return;
    }
    throw error;
  }
  await storeAudio(userId, upserted, alive);
}

async function once(api: SyncApi, userId: string, alive: () => boolean): Promise<number> {
  if (!navigator.onLine || !alive()) {
    return 0;
  }
  const pushed = await push(api, userId, alive);
  await refresh(api, userId, pushed.touched, alive);
  // A review may name a card that only the waiting changes create.
  if (!pushed.complete) {
    return 0;
  }
  const reviews = await flushOutbox(
    userId,
    async (items, key) => {
      const result = await api.syncReviews(items, key);
      if (alive()) {
        await applyDueDates(userId, result.states);
      }
      return result;
    },
    alive,
  );
  await pull(api, userId, alive);
  return reviews;
}

/**
 * Sends everything that waits (card and grammar changes, then reviews) and reads what changed
 * elsewhere. One round per learner at a time; `current` is false as soon as somebody else is
 * signed in, because a request would then carry their cookie.
 */
export function syncNow(
  api: SyncApi,
  userId: string,
  current: () => boolean = () => true,
): Promise<SyncReport> {
  const active = running.get(userId);
  if (active !== undefined) {
    again.add(userId);
    return active;
  }
  const kept = until(userId);
  const alive = () => current() && kept();
  const job = (async () => {
    let reviews = 0;
    let clock: boolean;
    // Nothing may be awaited after the last check, or a request made meanwhile would be lost.
    do {
      again.delete(userId);
      reviews += await once(api, userId, alive);
      clock = (await readQueue(userId)).some((entry) => entry.future === true);
    } while (again.has(userId));
    return { reviews, clock };
  })().finally(() => {
    running.delete(userId);
  });
  running.set(userId, job);
  return job;
}
