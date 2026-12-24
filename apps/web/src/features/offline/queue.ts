import { uuidv7 } from "../../api/uuid";
import type { Card, CardEditOp, CardUpdateResult, CreateCardRequest } from "../../api/vocabulary";
import { ApiError, NetworkError } from "../../api/errors";
import { applyOp, fieldRevision, fieldValue, newCard, withField } from "./cards";
import { write } from "./db";
import type { Tx } from "./db";
import { offlineEnv } from "./env";
import { aliasIn, cardIn, prefixOf, queueIn, userKey } from "./store";
import type { QueueEntry } from "./store";

const now = (): string => new Date(offlineEnv.now()).toISOString();

async function append(tx: Tx, userId: string, entry: QueueEntry): Promise<void> {
  const last = (await queueIn(tx, userId)).at(-1);
  const next = last === undefined ? 1 : Number(last.key.slice(prefixOf(userId).length)) + 1;
  await tx.put("queue", userKey(userId, String(next).padStart(12, "0")), entry);
}

const notFound = () => new ApiError({ status: 404, code: "NOT_FOUND" });

async function held(tx: Tx, userId: string, cardId: string): Promise<Card> {
  const id = (await aliasIn(tx, userId, cardId)) ?? cardId;
  const card = await cardIn(tx, userId, id);
  if (card === null) {
    throw notFound();
  }
  return card;
}

export async function queueCreate(userId: string, request: CreateCardRequest): Promise<Card> {
  const at = now();
  const card = newCard(uuidv7(offlineEnv.now()), request, at);
  await write(async (tx) => {
    await tx.put("cards", userKey(userId, card.id), card);
    await append(tx, userId, {
      op: { op: "card_create", op_id: uuidv7(), at, card_id: card.id, card: request },
      attempted: false,
      label: request.headword,
    });
  });
  return card;
}

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

/** One op per field, so that a later change of the same field can replace it. */
export async function queueEdit(
  userId: string,
  cardId: string,
  edits: readonly CardEditOp[],
): Promise<CardUpdateResult> {
  // Only the server still knows what a field held before.
  if (edits.some((edit) => edit.restore_previous === true)) {
    throw new NetworkError();
  }
  const at = now();
  const card = await write(async (tx) => {
    let card = await held(tx, userId, cardId);
    for (const edit of edits) {
      const value = edit.value ?? null;
      if (same(fieldValue(card, edit.field), value)) {
        continue;
      }
      const waiting = (await queueIn(tx, userId)).find(
        (entry) =>
          !entry.attempted &&
          entry.op.op === "card_edit" &&
          entry.op.card_id === card.id &&
          entry.op.edits[0]?.field === edit.field,
      );
      if (waiting !== undefined && waiting.op.op === "card_edit") {
        const { key, ...entry } = waiting;
        const base = waiting.op.edits[0]?.base_revision ?? fieldRevision(card, edit.field);
        await tx.put("queue", key, {
          ...entry,
          op: { ...waiting.op, at, edits: [{ field: edit.field, base_revision: base, value }] },
        });
        card = withField(card, edit.field, value, false);
      } else {
        const op = {
          op: "card_edit" as const,
          op_id: uuidv7(),
          at,
          card_id: card.id,
          edits: [{ field: edit.field, base_revision: fieldRevision(card, edit.field), value }],
        };
        await append(tx, userId, { op, attempted: false, label: card.headword });
        card = applyOp(card, op) ?? card;
      }
      await tx.put("cards", userKey(userId, card.id), card);
    }
    return card;
  });
  return { card, conflicts: [] };
}

export async function queueDelete(userId: string, cardId: string): Promise<void> {
  const at = now();
  await write(async (tx) => {
    const card = await held(tx, userId, cardId);
    await append(tx, userId, {
      op: {
        op: "card_delete",
        op_id: uuidv7(),
        at,
        card_id: card.id,
        base_revision: card.revision,
      },
      attempted: false,
      label: card.headword,
      removed: card,
    });
    await tx.del("cards", userKey(userId, card.id));
  });
}

/** Takes back a delete that was never sent; null when there is none. */
export function takeBackDelete(userId: string, cardId: string): Promise<Card | null> {
  return write(async (tx) => {
    const waiting = (await queueIn(tx, userId)).find(
      (entry) => !entry.attempted && entry.op.op === "card_delete" && entry.op.card_id === cardId,
    );
    if (waiting?.removed === undefined) {
      return null;
    }
    await tx.del("queue", waiting.key);
    await tx.put("cards", userKey(userId, cardId), waiting.removed);
    return waiting.removed;
  });
}

export async function queueGrammarAnswer(
  userId: string,
  answer: { topic: string; exerciseId: string; value: string | string[] },
): Promise<void> {
  const at = now();
  await write((tx) =>
    append(tx, userId, {
      op: {
        op: "grammar_answer",
        op_id: uuidv7(),
        at,
        exercise_id: answer.exerciseId,
        value: answer.value,
      },
      attempted: false,
      label: answer.topic,
      topic: answer.topic,
    }),
  );
}
