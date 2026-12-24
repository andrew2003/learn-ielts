import type { Me } from "../../api/client";
import type { ErrorPatternDetail } from "../../api/learning";
import type { SyncOp, SyncPackTopic } from "../../api/sync";
import type { Card, CardField } from "../../api/vocabulary";
import { read, write, writeWhile } from "./db";
import type { Tx } from "./db";
import { offlineEnv } from "./env";

export interface PackRecord {
  etag: string | null;
  cursor: string;
  generated_at: string;
  downloaded_at: string;
  grammar: SyncPackTopic[];
  errors: ErrorPatternDetail[];
  audio_skipped: number;
  audio_capped: boolean;
}

export interface QueueEntry {
  op: SyncOp;
  /** A send was tried: the server may hold the op, so it is never changed. */
  attempted: boolean;
  /** The server refused it because the clock of this device is ahead. */
  future?: boolean;
  /** The word, to name the change to the learner. */
  label: string;
  topic?: string;
  /** The card a delete removed, so that it can be taken back. */
  removed?: Card;
}

export type FieldValue = string | string[] | null;

export interface FieldValueOf {
  field: CardField;
  value: FieldValue;
}

export type Conflict = { opId: string; label: string } & (
  | {
      kind: "field";
      cardId: string;
      field: CardField;
      mine: FieldValue;
      /** Unset until the server's card could be read. */
      theirs?: FieldValue;
      currentRevision: number;
    }
  | { kind: "delete_refused"; cardId: string }
  | {
      kind: "edit_of_deleted";
      cardId: string;
      /** Whether the card is back. Unset until the server's card could be read. */
      alive?: boolean;
      mine: FieldValueOf[];
    }
  | { kind: "rejected"; grammar: boolean }
);

export type StoredConflict = Conflict & { key: string };

export type Accent = "uk" | "us";

export interface AudioFile {
  bytes: ArrayBuffer;
  type: string;
}

/** Size of each stored file, by `<card id>|<accent>`. */
export type AudioIndex = Record<string, number>;

export const userKey = (userId: string, ...parts: string[]): string => [userId, ...parts].join("|");

export const prefixOf = (userId: string): string => `${userId}|`;

export const audioKey = (cardId: string, accent: Accent): string => `${cardId}|${accent}`;

export const packIn = async (tx: Tx, userId: string): Promise<PackRecord | null> =>
  ((await tx.get("pack", prefixOf(userId))) as PackRecord | undefined) ?? null;

export const readPack = (userId: string): Promise<PackRecord | null> =>
  read((tx) => packIn(tx, userId));

export const readCards = async (userId: string): Promise<Card[]> =>
  (await read((tx) => tx.list("cards", prefixOf(userId)))).map((row) => row.value as Card);

export const cardIn = async (tx: Tx, userId: string, cardId: string): Promise<Card | null> =>
  ((await tx.get("cards", userKey(userId, cardId))) as Card | undefined) ?? null;

export const readCard = (userId: string, cardId: string): Promise<Card | null> =>
  read((tx) => cardIn(tx, userId, cardId));

export const queueIn = async (tx: Tx, userId: string) =>
  (await tx.list("queue", prefixOf(userId))).map((row) => ({
    key: row.key,
    ...(row.value as QueueEntry),
  }));

export type Queued = Awaited<ReturnType<typeof queueIn>>[number];

export const readQueue = (userId: string): Promise<Queued[]> => read((tx) => queueIn(tx, userId));

export const readConflicts = async (userId: string): Promise<StoredConflict[]> =>
  (await read((tx) => tx.list("conflicts", prefixOf(userId)))).map((row) => ({
    ...(row.value as Conflict),
    key: row.key,
  }));

export const aliasIn = async (tx: Tx, userId: string, cardId: string): Promise<string | null> =>
  ((await tx.get("aliases", userKey(userId, cardId))) as string | undefined) ?? null;

export const readAlias = (userId: string, cardId: string): Promise<string | null> =>
  read((tx) => aliasIn(tx, userId, cardId));

export const audioIndexIn = async (tx: Tx, userId: string): Promise<AudioIndex> =>
  ((await tx.get("meta", userKey(userId, "audio"))) as AudioIndex | undefined) ?? {};

export const audioIndex = (userId: string): Promise<AudioIndex> =>
  read((tx) => audioIndexIn(tx, userId));

export const readAudio = async (
  userId: string,
  cardId: string,
  accent: Accent,
): Promise<AudioFile | null> =>
  ((await read((tx) => tx.get("audio", userKey(userId, cardId, accent)))) as
    AudioFile | undefined) ?? null;

/** The one learner whose sign-in this device remembers. */
export async function savedMe(): Promise<Me | null> {
  const rows = await read((tx) => tx.list("meta", ""));
  const row = rows.find((item) => item.key.endsWith("|me"));
  return row === undefined ? null : (row.value as Me);
}

export async function saveMe(me: Me, alive: () => boolean): Promise<void> {
  await writeWhile(alive, (tx) => tx.put("meta", userKey(me.id, "me"), me));
}

export const forgetMe = (userId: string): Promise<void> =>
  write((tx) => tx.del("meta", userKey(userId, "me")));

/** Local study stays locked until this time, or until the exam is handed in. */
export const markExam = (userId: string, attemptId: string, until: number): Promise<void> =>
  write((tx) => tx.put("meta", userKey(userId, "exam", attemptId), until));

export const clearExam = (userId: string, attemptId: string): Promise<void> =>
  write((tx) => tx.del("meta", userKey(userId, "exam", attemptId)));

export async function examOpen(userId: string): Promise<boolean> {
  const rows = await read((tx) => tx.list("meta", userKey(userId, "exam", "")));
  return rows.some((row) => (row.value as number) > offlineEnv.now());
}

export const readPersisted = async (userId: string): Promise<boolean | null> =>
  ((await read((tx) => tx.get("meta", userKey(userId, "persist")))) as boolean | undefined) ?? null;

export async function savePersisted(
  userId: string,
  persisted: boolean,
  alive: () => boolean,
): Promise<void> {
  await writeWhile(alive, (tx) => tx.put("meta", userKey(userId, "persist"), persisted));
}

/** The downloaded copy. Changes that wait to be sent stay. */
export async function deleteDownloaded(userId: string): Promise<void> {
  await write(async (tx) => {
    await tx.del("pack", prefixOf(userId));
    await tx.delPrefix("cards", prefixOf(userId));
    await tx.delPrefix("audio", prefixOf(userId));
    await tx.del("meta", userKey(userId, "audio"));
  });
}

/** Everything this device holds for one learner. */
export async function deleteEverything(userId: string): Promise<void> {
  await write(async (tx) => {
    await tx.del("pack", prefixOf(userId));
    for (const store of ["cards", "audio", "queue", "conflicts", "aliases", "meta"] as const) {
      await tx.delPrefix(store, prefixOf(userId));
    }
  });
}
