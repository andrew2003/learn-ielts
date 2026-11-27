import { roomDb } from "../store/db";

export const AUDIO_MAX_AGE_MS = 7 * 24 * 3600 * 1000;
export const AUDIO_MAX_BYTES = 600 * 1024 * 1024;

interface AudioEntry {
  bytes: ArrayBuffer;
}

interface AudioIndex {
  userId: string;
  sha256: string;
  size: number;
  storedAt: number;
}

const audioKey = (userId: string, sha: string) => `${userId}|${sha}`;
const indexKey = (userId: string, sha: string) => `${userId}|audio|${sha}`;
const INDEX_MARK = "|audio|";

export async function putAudio(
  userId: string,
  sha256: string,
  bytes: ArrayBuffer,
  now: number,
): Promise<void> {
  await roomDb.put("audio", audioKey(userId, sha256), { bytes } satisfies AudioEntry);
  await roomDb.put("meta", indexKey(userId, sha256), {
    userId,
    sha256,
    size: bytes.byteLength,
    storedAt: now,
  } satisfies AudioIndex);
}

export async function getAudio(userId: string, sha256: string): Promise<ArrayBuffer | null> {
  const entry = (await roomDb.get("audio", audioKey(userId, sha256))) as AudioEntry | undefined;
  return entry?.bytes ?? null;
}

export async function hasAudio(userId: string, sha256: string): Promise<boolean> {
  return (await roomDb.get("meta", indexKey(userId, sha256))) !== undefined;
}

async function dropAudio(entry: AudioIndex): Promise<void> {
  await roomDb.del("audio", audioKey(entry.userId, entry.sha256));
  await roomDb.del("meta", indexKey(entry.userId, entry.sha256));
}

/** Removes audio older than 7 days; when the rest is over the cap, the oldest go first. */
export async function evictAudio(
  now: number,
  limits: { maxAgeMs?: number; maxBytes?: number } = {},
  keep: ReadonlySet<string> = new Set(),
): Promise<string[]> {
  const maxAge = limits.maxAgeMs ?? AUDIO_MAX_AGE_MS;
  const maxBytes = limits.maxBytes ?? AUDIO_MAX_BYTES;
  const rows = (await roomDb.list("meta", ""))
    .filter(({ key }) => key.includes(INDEX_MARK))
    .map(({ value }) => value as AudioIndex)
    .sort((a, b) => a.storedAt - b.storedAt);
  const removed: string[] = [];
  let total = rows.reduce((sum, row) => sum + row.size, 0);
  for (const row of rows) {
    const old = now - row.storedAt > maxAge;
    const heavy = total > maxBytes && !keep.has(row.sha256);
    if (old || heavy) {
      await dropAudio(row);
      total -= row.size;
      removed.push(`${row.userId}|${row.sha256}`);
    }
  }
  return removed;
}
