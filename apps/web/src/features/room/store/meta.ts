import { roomDb } from "./db";

export interface AttemptMeta {
  /** Next answer `seq` to hand out. */
  nextSeq: number;
  /** Next `seq` of an exam event. */
  nextEventSeq: number;
  /** Server time minus device time, in milliseconds, at the last reply. */
  offsetMs: number;
  /** Highest `seq` the server confirmed. */
  version: number;
  /** Answers the server refused for good (unknown question, invalid value). */
  dropped: number;
}

const EMPTY: AttemptMeta = { nextSeq: 1, nextEventSeq: 1, offsetMs: 0, version: 0, dropped: 0 };

export const metaKey = (userId: string, attemptId: string) => `${userId}|${attemptId}`;

export async function readMeta(userId: string, attemptId: string): Promise<AttemptMeta> {
  const stored = (await roomDb.get("meta", metaKey(userId, attemptId))) as
    Partial<AttemptMeta> | undefined;
  return { ...EMPTY, ...stored };
}

async function change(
  userId: string,
  attemptId: string,
  work: (meta: AttemptMeta) => AttemptMeta,
): Promise<AttemptMeta> {
  return roomDb.update<AttemptMeta>("meta", metaKey(userId, attemptId), (old) =>
    work({ ...EMPTY, ...old }),
  );
}

/** Reserves `count` numbers inside one transaction, so two tabs never reuse one. Returns the first. */
export async function takeSeq(userId: string, attemptId: string, count = 1): Promise<number> {
  const after = await change(userId, attemptId, (meta) => ({
    ...meta,
    nextSeq: meta.nextSeq + count,
  }));
  return after.nextSeq - count;
}

export async function takeEventSeq(userId: string, attemptId: string): Promise<number> {
  const after = await change(userId, attemptId, (meta) => ({
    ...meta,
    nextEventSeq: meta.nextEventSeq + 1,
  }));
  return after.nextEventSeq - 1;
}

/** After a claim the counter is at least `version + 1`. */
export async function raiseSeq(userId: string, attemptId: string, version: number): Promise<void> {
  await change(userId, attemptId, (meta) => ({
    ...meta,
    nextSeq: Math.max(meta.nextSeq, version + 1),
    version: Math.max(meta.version, version),
  }));
}

export async function rememberVersion(
  userId: string,
  attemptId: string,
  version: number,
): Promise<void> {
  await change(userId, attemptId, (meta) => ({
    ...meta,
    version: Math.max(meta.version, version),
  }));
}

export async function setOffset(
  userId: string,
  attemptId: string,
  offsetMs: number,
): Promise<void> {
  await change(userId, attemptId, (meta) => ({ ...meta, offsetMs }));
}

export async function countDropped(
  userId: string,
  attemptId: string,
  count: number,
): Promise<void> {
  await change(userId, attemptId, (meta) => ({ ...meta, dropped: meta.dropped + count }));
}
