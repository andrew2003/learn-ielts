import type { Annotations } from "../../../api/practice";
import { roomDb } from "../store/db";
import type { Item } from "./model";

/** The list as the device keeps it: what the learner sees, and what the server last confirmed. */
export interface StoredAnnotations {
  items: Item[];
  /** The server version the next send is based on. */
  base_version: number;
  /** The device has changes the server has not confirmed. */
  dirty: boolean;
  /** Counts local changes, so a send that overlapped an edit knows it is not clean yet. */
  rev: number;
}

const keyOf = (userId: string, attemptId: string) => `${userId}|${attemptId}|annotations`;

export async function readAnnotations(
  userId: string,
  attemptId: string,
): Promise<StoredAnnotations | null> {
  const stored = (await roomDb.get("meta", keyOf(userId, attemptId))) as
    StoredAnnotations | undefined;
  return stored ?? null;
}

async function change(
  userId: string,
  attemptId: string,
  work: (old: StoredAnnotations) => StoredAnnotations,
): Promise<StoredAnnotations> {
  return roomDb.update<StoredAnnotations>("meta", keyOf(userId, attemptId), (old) =>
    work(old ?? { items: [], base_version: 0, dirty: false, rev: 0 }),
  );
}

/** A change made by the learner: kept on the device first, sent later. */
export function writeItems(
  userId: string,
  attemptId: string,
  items: Item[],
): Promise<StoredAnnotations> {
  return change(userId, attemptId, (old) => ({ ...old, items, dirty: true, rev: old.rev + 1 }));
}

/** The server accepted the list sent at `rev`; it is clean unless the learner changed it since. */
export function markSaved(
  userId: string,
  attemptId: string,
  rev: number,
  version: number,
): Promise<StoredAnnotations> {
  return change(userId, attemptId, (old) => ({
    ...old,
    base_version: version,
    dirty: old.rev !== rev,
  }));
}

/** The next send is based on this server version; the list stays as it is. */
export function setBaseVersion(
  userId: string,
  attemptId: string,
  version: number,
): Promise<StoredAnnotations> {
  return change(userId, attemptId, (old) => ({ ...old, base_version: version }));
}

/**
 * The server's list arrived. A clean device list is replaced by it; a list with unsent changes is
 * kept and will be sent on top of the server's version.
 */
export function adoptServer(
  userId: string,
  attemptId: string,
  server: Annotations,
): Promise<StoredAnnotations> {
  return change(userId, attemptId, (old) =>
    old.dirty
      ? { ...old, base_version: server.version }
      : { ...old, items: server.items, base_version: server.version },
  );
}
