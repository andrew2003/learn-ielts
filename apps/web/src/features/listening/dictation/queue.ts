import { ApiError } from "../../../api/errors";
import type { SaveDictationRequest } from "../../../api/learning";

type QueueStorage = Pick<Storage, "getItem" | "setItem">;

export const queueKey = (userId: string): string => `learn-ielts:dictation-queue:v1:${userId}`;
export const MAX_QUEUED = 50;
export const MAX_INPUT = 500;

export interface QueuedSave {
  key: string;
  body: SaveDictationRequest;
}

function isQueued(value: unknown): value is QueuedSave {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const item = value as { key?: unknown; body?: { op_id?: unknown } };
  return typeof item.key === "string" && typeof item.body?.op_id === "string";
}

export function readQueue(storage: QueueStorage | null, userId: string): QueuedSave[] {
  try {
    const text = storage?.getItem(queueKey(userId));
    const parsed: unknown = text === null || text === undefined ? [] : JSON.parse(text);
    return Array.isArray(parsed) ? (parsed as unknown[]).filter(isQueued) : [];
  } catch {
    return [];
  }
}

function writeQueue(storage: QueueStorage | null, userId: string, items: QueuedSave[]): void {
  try {
    storage?.setItem(queueKey(userId), JSON.stringify(items));
  } catch {
    // Nothing more can be kept on this device.
  }
}

/** Keeps a save for later; the same `op_id` is kept once and the oldest are dropped past the limit. */
export function enqueue(storage: QueueStorage | null, userId: string, item: QueuedSave): void {
  const rest = readQueue(storage, userId).filter((old) => old.body.op_id !== item.body.op_id);
  writeQueue(storage, userId, [...rest, item].slice(-MAX_QUEUED));
}

function remove(storage: QueueStorage | null, userId: string, opId: string): void {
  writeQueue(
    storage,
    userId,
    readQueue(storage, userId).filter((item) => item.body.op_id !== opId),
  );
}

/** A refusal that sending again cannot fix. A lapsed login (401, 403) keeps the work. */
function final(error: unknown): boolean {
  return (
    error instanceof ApiError &&
    error.status >= 400 &&
    error.status < 500 &&
    ![401, 403, 408, 429].includes(error.status)
  );
}

const running = new Map<string, Promise<number>>();

/** Sends what waits, oldest first, one at a time; stops at the first failure that may pass. */
export function flushQueue(
  storage: QueueStorage | null,
  userId: string,
  send: (body: SaveDictationRequest, key: string) => Promise<unknown>,
): Promise<number> {
  const active = running.get(userId);
  if (active !== undefined) {
    return active;
  }
  const run = (async () => {
    let sent = 0;
    for (const item of readQueue(storage, userId)) {
      try {
        await send(item.body, item.key);
        sent += 1;
      } catch (error) {
        if (!final(error)) {
          break;
        }
      }
      remove(storage, userId, item.body.op_id);
    }
    return sent;
  })();
  running.set(userId, run);
  const clear = () => {
    if (running.get(userId) === run) {
      running.delete(userId);
    }
  };
  void run.then(clear, clear);
  return run;
}
