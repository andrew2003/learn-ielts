import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import type { ReviewInput, ReviewOp, ReviewRating, SyncReviewsResult } from "../../api/vocabulary";

export const outboxKey = (userId: string): string => `learn-ielts:review-outbox:v1:${userId}`;
export const MAX_BATCH = 500;

export interface OutboxNotices {
  /** Reviews the server will never take. */
  lost: number;
  /** A review is dated in the future by the clock of this device. */
  clock: boolean;
}

const NO_NOTICES: OutboxNotices = { lost: 0, clock: false };

/** Only set when this device cannot store the queue; then memory is the only copy. */
const volatile = new Map<string, ReviewOp[]>();
const notices = new Map<string, OutboxNotices>();
const running = new Map<string, Promise<number>>();
const again = new Set<string>();
const keys = new Map<string, string>();
const listeners = new Set<() => void>();
let version = 0;

function changed(): void {
  version += 1;
  for (const listener of listeners) {
    listener();
  }
}

export function subscribeOutbox(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export const outboxVersion = (): number => version;

/** Tests start every case with an empty memory. */
export function resetOutbox(): void {
  volatile.clear();
  notices.clear();
  running.clear();
  again.clear();
  keys.clear();
  changed();
}

function isOp(value: unknown): value is ReviewOp {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const op = value as Record<string, unknown>;
  return (
    typeof op["op_id"] === "string" &&
    typeof op["reviewed_at"] === "string" &&
    (typeof op["undo_op_id"] === "string" || typeof op["card_id"] === "string")
  );
}

export function readOutbox(userId: string): ReviewOp[] {
  const kept = volatile.get(userId);
  if (kept !== undefined) {
    return kept;
  }
  try {
    const text = localStorage.getItem(outboxKey(userId));
    const parsed: unknown = text === null ? [] : JSON.parse(text);
    return Array.isArray(parsed) ? (parsed as unknown[]).filter(isOp) : [];
  } catch {
    return [];
  }
}

function write(userId: string, ops: ReviewOp[]): void {
  try {
    localStorage.setItem(outboxKey(userId), JSON.stringify(ops));
    volatile.delete(userId);
  } catch {
    volatile.set(userId, ops);
  }
  changed();
}

/** Drops what waits, for a learner who signed out. */
export function clearOutbox(userId: string): void {
  volatile.delete(userId);
  notices.delete(userId);
  try {
    localStorage.removeItem(outboxKey(userId));
  } catch {
    // A browser without storage holds nothing to drop.
  }
  changed();
}

export const outboxIsVolatile = (userId: string): boolean => volatile.has(userId);

export const outboxNotices = (userId: string): OutboxNotices => notices.get(userId) ?? NO_NOTICES;

export function appendReview(userId: string, op: ReviewOp): void {
  write(userId, [...readOutbox(userId), op]);
}

/**
 * Takes a queued or sent review back and records the same answer with another rating. Nothing is
 * removed from the queue: the server applies the three in order.
 */
export function rerateReview(
  userId: string,
  previous: ReviewInput,
  rating: ReviewRating,
  now: number,
): ReviewInput {
  appendReview(userId, {
    op_id: uuidv7(),
    undo_op_id: previous.op_id,
    reviewed_at: new Date(now).toISOString(),
  });
  const next = { ...previous, op_id: uuidv7(), rating };
  appendReview(userId, next);
  return next;
}

const undone = (ops: ReviewOp[]): Set<string> =>
  new Set(ops.flatMap((op) => ("undo_op_id" in op ? [op.undo_op_id] : [])));

export const memoryKey = (cardId: string, memory: string): string => `${cardId}:${memory}`;

/** Card memories with a review that waits here and was not taken back. */
export function queuedMemories(userId: string): Set<string> {
  const ops = readOutbox(userId);
  const taken = undone(ops);
  return new Set(
    ops.flatMap((op) =>
      "card_id" in op && !taken.has(op.op_id) ? [memoryKey(op.card_id, op.memory)] : [],
    ),
  );
}

export const waitingCount = (userId: string): number => readOutbox(userId).length;

type Send = (items: ReviewOp[], key: string) => Promise<SyncReviewsResult>;

const refusedBody = (error: unknown): boolean =>
  error instanceof ApiError && (error.status === 400 || error.status === 422);

/** The same body keeps its key while the outcome is unknown; a refusal ends the intent. */
async function send(sender: Send, items: ReviewOp[]): Promise<SyncReviewsResult> {
  const body = JSON.stringify(items);
  const key = keys.get(body) ?? uuidv7();
  keys.set(body, key);
  try {
    const result = await sender(items, key);
    keys.delete(body);
    return result;
  } catch (error) {
    if (error instanceof ApiError && error.status < 500) {
      keys.delete(body);
    }
    throw error;
  }
}

function addNotice(userId: string, lost: number, clock: boolean): void {
  const old = outboxNotices(userId);
  notices.set(userId, { lost: old.lost + lost, clock: clock || old.clock });
}

function drop(userId: string, ids: Set<string>): number {
  const before = readOutbox(userId);
  const after = before.filter((op) => !ids.has(op.op_id));
  write(userId, after);
  return before.length - after.length;
}

function settle(userId: string, sent: ReviewOp[], result: SyncReviewsResult): number {
  const done = new Set([...result.applied, ...result.duplicates]);
  let lost = 0;
  let clock = false;
  const queued = new Set(readOutbox(userId).map((op) => op.op_id));
  const refused = new Map(result.rejected.map((item) => [item.op_id, item.code]));
  // In sending order, so a target is settled before the undo that names it.
  for (const op of sent) {
    const code = refused.get(op.op_id);
    if (code === undefined) {
      continue;
    }
    if (code === "FUTURE_TIME") {
      clock = true;
    } else if (!("undo_op_id" in op) || !queued.has(op.undo_op_id) || done.has(op.undo_op_id)) {
      done.add(op.op_id);
      lost += 1;
    }
  }
  addNotice(userId, lost, clock);
  return drop(userId, done);
}

async function oneByOne(
  userId: string,
  sender: Send,
  batch: ReviewOp[],
  current: () => boolean,
): Promise<number> {
  let removed = 0;
  for (const op of batch) {
    if (!current()) {
      break;
    }
    try {
      removed += settle(userId, [op], await send(sender, [op]));
    } catch (error) {
      if (!refusedBody(error)) {
        throw error;
      }
      addNotice(userId, 1, false);
      removed += drop(userId, new Set([op.op_id]));
    }
  }
  return removed;
}

async function run(userId: string, sender: Send, current: () => boolean): Promise<number> {
  let total = 0;
  for (;;) {
    const batch = readOutbox(userId).slice(0, MAX_BATCH);
    if (batch.length === 0 || !current()) {
      return total;
    }
    let removed: number;
    try {
      try {
        removed = settle(userId, batch, await send(sender, batch));
      } catch (error) {
        if (!refusedBody(error)) {
          throw error;
        }
        removed = await oneByOne(userId, sender, batch, current);
      }
    } catch {
      // Everything that is left may be taken later.
      return total;
    }
    if (removed === 0) {
      return total;
    }
    total += removed;
  }
}

/**
 * Sends what waits, oldest first, one flush per learner at a time. `current` is false as soon as
 * somebody else is signed in: the request would then carry their cookie.
 */
export function flushOutbox(userId: string, sender: Send, current: () => boolean): Promise<number> {
  const active = running.get(userId);
  if (active !== undefined) {
    again.add(userId);
    return active;
  }
  const job = (async () => {
    let total = 0;
    do {
      again.delete(userId);
      total += await run(userId, sender, current);
    } while (again.has(userId));
    return total;
  })().finally(() => {
    running.delete(userId);
  });
  running.set(userId, job);
  return job;
}
