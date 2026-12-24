import type { Card } from "../../api/vocabulary";
import { writeWhile } from "./db";
import type { Tx } from "./db";
import { offlineEnv } from "./env";
import { audioIndex, audioIndexIn, audioKey, packIn, readAudio, userKey } from "./store";
import type { Accent } from "./store";

const PREFIX = "offline-audio:";
const ACCENTS: readonly Accent[] = ["uk", "us"];
const AT_ONCE = 3;

/** Stands for a file kept on this device until it is about to be played. */
export const offlineAudioUrl = (userId: string, cardId: string, accent: Accent): string =>
  `${PREFIX}${userId}|${cardId}|${accent}`;

export const isOfflineAudio = (url: string): boolean => url.startsWith(PREFIX);

/** An address the player can load, or null when the file is gone. The caller revokes it. */
export async function loadOfflineAudio(url: string): Promise<string | null> {
  const [userId, cardId, accent] = url.slice(PREFIX.length).split("|");
  if (userId === undefined || cardId === undefined || (accent !== "uk" && accent !== "us")) {
    return null;
  }
  const file = await readAudio(userId, cardId, accent);
  return file === null ? null : URL.createObjectURL(new Blob([file.bytes], { type: file.type }));
}

export async function dropAudio(tx: Tx, userId: string, cardIds: readonly string[]): Promise<void> {
  const index = await audioIndexIn(tx, userId);
  const dropped = new Set<string>();
  for (const cardId of cardIds) {
    for (const accent of ACCENTS) {
      if (index[audioKey(cardId, accent)] !== undefined) {
        dropped.add(audioKey(cardId, accent));
        await tx.del("audio", userKey(userId, cardId, accent));
      }
    }
  }
  const kept = Object.entries(index).filter(([key]) => !dropped.has(key));
  await tx.put("meta", userKey(userId, "audio"), Object.fromEntries(kept));
}

export interface AudioOutcome {
  skipped: number;
  capped: boolean;
}

/**
 * Fetches the files of these cards that are not stored yet. The signed links are not kept. Stops
 * without storing more once `alive` is false or the download is gone, here or in another tab.
 */
export async function storeAudio(
  userId: string,
  cards: readonly Card[],
  alive: () => boolean,
  onProgress?: (done: number, total: number) => void,
): Promise<AudioOutcome> {
  const index = await audioIndex(userId);
  let total = Object.values(index).reduce((sum, size) => sum + size, 0);
  const waiting = cards.flatMap((card) =>
    ACCENTS.flatMap((accent) => {
      const url = card[`audio_${accent}_url`];
      return url === null || index[audioKey(card.id, accent)] !== undefined
        ? []
        : [{ cardId: card.id, accent, url }];
    }),
  );
  const count = waiting.length;
  const outcome: AudioOutcome = { skipped: 0, capped: false };
  let done = 0;
  let wanted = true;
  const going = () => wanted && alive();
  const worker = async () => {
    for (let next = waiting.shift(); next !== undefined && going(); next = waiting.shift()) {
      const { cardId, accent, url } = next;
      try {
        const response = await offlineEnv.fetch(url);
        if (!response.ok) {
          outcome.skipped += 1;
          continue;
        }
        const type = response.headers.get("Content-Type") ?? "audio/mpeg";
        const bytes = await response.arrayBuffer();
        if (!going()) {
          return;
        }
        if (outcome.capped || total + bytes.byteLength > offlineEnv.maxAudioBytes) {
          outcome.capped = true;
          return;
        }
        total += bytes.byteLength;
        const stored = await writeWhile(going, async (tx) => {
          if ((await packIn(tx, userId)) === null) {
            return false;
          }
          const held = await audioIndexIn(tx, userId);
          await tx.put("audio", userKey(userId, cardId, accent), { bytes, type });
          await tx.put("meta", userKey(userId, "audio"), {
            ...held,
            [audioKey(cardId, accent)]: bytes.byteLength,
          });
          return true;
        });
        if (stored !== true) {
          wanted = false;
          return;
        }
      } catch {
        outcome.skipped += 1;
      } finally {
        done += 1;
        onProgress?.(done, count);
      }
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, worker));
  return outcome;
}
