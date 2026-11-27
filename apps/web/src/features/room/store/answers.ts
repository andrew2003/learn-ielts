import { uuidv7 } from "../../../api/uuid";
import type { CurrentResponse, ResponseOp, ResponseValue } from "../../../api/practice";
import { roomDb } from "./db";
import { takeSeq } from "./meta";

/** The last value of one question and whether it still has to become an operation. */
export interface AnswerRecord {
  question_id: string;
  value: ResponseValue;
  /** Time the learner typed it, already corrected by the clock offset. */
  ts: string;
  dirty: boolean;
  /** `seq` of the last operation made from it, or the server's `seq` when it came from there. */
  seq: number;
}

const listAnswers = async (prefix: string) =>
  (await roomDb.list("ops", prefix)) as { key: string; value: AnswerRecord }[];
const listOps = async (prefix: string) =>
  (await roomDb.list("ops", prefix)) as { key: string; value: ResponseOp }[];

const answerPrefix = (userId: string, attemptId: string) => `a|${userId}|${attemptId}|`;
const opPrefix = (userId: string, attemptId: string) => `o|${userId}|${attemptId}|`;
const answerKey = (userId: string, attemptId: string, questionId: string) =>
  `${answerPrefix(userId, attemptId)}${questionId}`;
const opKey = (userId: string, attemptId: string, seq: number) =>
  `${opPrefix(userId, attemptId)}${String(seq).padStart(10, "0")}`;

export async function setAnswer(
  userId: string,
  attemptId: string,
  questionId: string,
  value: ResponseValue,
  ts: string,
): Promise<void> {
  await roomDb.update<AnswerRecord>("ops", answerKey(userId, attemptId, questionId), (old) => ({
    question_id: questionId,
    value,
    ts,
    dirty: true,
    seq: old?.seq ?? 0,
  }));
}

export async function readAnswers(
  userId: string,
  attemptId: string,
): Promise<Record<string, ResponseValue>> {
  const rows = await listAnswers(answerPrefix(userId, attemptId));
  const out: Record<string, ResponseValue> = {};
  for (const { value } of rows) {
    out[value.question_id] = value.value;
  }
  return out;
}

/** Turns questions that changed since the last operation into operations in the outbox. */
export async function makeOps(
  userId: string,
  attemptId: string,
  only?: readonly string[],
): Promise<ResponseOp[]> {
  const rows = await listAnswers(answerPrefix(userId, attemptId));
  const dirty = rows
    .map((row) => row.value)
    .filter((rec) => rec.dirty && (only === undefined || only.includes(rec.question_id)));
  if (dirty.length === 0) {
    return [];
  }
  const first = await takeSeq(userId, attemptId, dirty.length);
  const made: ResponseOp[] = [];
  for (const [index, rec] of dirty.entries()) {
    const op: ResponseOp = {
      op_id: uuidv7(),
      seq: first + index,
      question_id: rec.question_id,
      value: rec.value,
      client_ts: rec.ts,
    };
    const taken = await roomDb.atomic("ops", async (tx) => {
      const old = (await tx.get(answerKey(userId, attemptId, rec.question_id))) as
        AnswerRecord | undefined;
      if (old?.dirty !== true || old.ts !== rec.ts) {
        return false;
      }
      await tx.put(opKey(userId, attemptId, op.seq), op);
      await tx.put(answerKey(userId, attemptId, rec.question_id), {
        ...old,
        dirty: false,
        seq: op.seq,
      });
      return true;
    });
    if (taken) {
      made.push(op);
    }
  }
  return made;
}

/** Operations that were made and not yet confirmed by the server, oldest first. */
export async function pending(userId: string, attemptId: string): Promise<ResponseOp[]> {
  const rows = await listOps(opPrefix(userId, attemptId));
  return rows.map((row) => row.value);
}

/** The server applied these: they never go out again. */
export async function markSent(
  userId: string,
  attemptId: string,
  opIds: readonly string[],
): Promise<void> {
  if (opIds.length === 0) {
    return;
  }
  const rows = await listOps(opPrefix(userId, attemptId));
  for (const { key, value } of rows) {
    if (opIds.includes(value.op_id)) {
      await roomDb.del("ops", key);
    }
  }
}

/** A new operation in place of a refused one, same value, new identity. */
export async function reissue(
  userId: string,
  attemptId: string,
  op: ResponseOp,
  clientTs: string,
): Promise<void> {
  const seq = await takeSeq(userId, attemptId);
  await roomDb.put("ops", opKey(userId, attemptId, seq), {
    ...op,
    op_id: uuidv7(),
    seq,
    client_ts: clientTs,
  } satisfies ResponseOp);
  await roomDb.update<AnswerRecord>("ops", answerKey(userId, attemptId, op.question_id), (old) =>
    old === undefined
      ? { question_id: op.question_id, value: op.value, ts: clientTs, dirty: false, seq }
      : { ...old, seq: old.dirty ? old.seq : seq },
  );
  await markSent(userId, attemptId, [op.op_id]);
}

export type ServerMode = "claim" | "adopt";

/**
 * Takes server values in. A question with unsent local edits keeps them unless the server's
 * `seq` is higher (claim) or never at all (adopt). Returns the questions whose value changed.
 */
export async function applyServer(
  userId: string,
  attemptId: string,
  responses: readonly CurrentResponse[],
  mode: ServerMode = "claim",
): Promise<string[]> {
  const queued = new Set((await pending(userId, attemptId)).map((op) => op.question_id));
  const changed: string[] = [];
  for (const server of responses) {
    const key = answerKey(userId, attemptId, server.question_id);
    await roomDb.update<AnswerRecord>("ops", key, (old) => {
      const unsent = old !== undefined && (old.dirty || queued.has(server.question_id));
      const take =
        old === undefined ||
        !unsent ||
        (mode === "claim" && server.seq > old.seq) ||
        (mode === "adopt" && !old.dirty && server.seq > old.seq);
      if (!take) {
        return old;
      }
      if (JSON.stringify(old?.value) !== JSON.stringify(server.value)) {
        changed.push(server.question_id);
      }
      return {
        question_id: server.question_id,
        value: server.value,
        ts: old?.ts ?? "",
        dirty: false,
        seq: server.seq,
      };
    });
  }
  return changed;
}

/** Questions with something the server has not confirmed, over all attempts of a user. */
export async function unsentCount(userId: string): Promise<number> {
  const unsent = new Set<string>();
  for (const { key, value } of await listAnswers(`a|${userId}|`)) {
    if (value.dirty) {
      unsent.add(`${key.split("|")[2] ?? ""}:${value.question_id}`);
    }
  }
  for (const { key, value } of await listOps(`o|${userId}|`)) {
    unsent.add(`${key.split("|")[2] ?? ""}:${value.question_id}`);
  }
  return unsent.size;
}

export async function unsentCountOf(userId: string, attemptId: string): Promise<number> {
  const unsent = new Set<string>();
  const rows = await listAnswers(answerPrefix(userId, attemptId));
  for (const { value } of rows) {
    if (value.dirty) {
      unsent.add(value.question_id);
    }
  }
  for (const op of await pending(userId, attemptId)) {
    unsent.add(op.question_id);
  }
  return unsent.size;
}
