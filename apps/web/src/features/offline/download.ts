import type { ApiClient } from "../../api/client";
import type { SyncPack } from "../../api/sync";
import { dropAudio, storeAudio } from "./audio";
import { applyOp, withoutLinks } from "./cards";
import { writeWhile } from "./db";
import { offlineEnv } from "./env";
import {
  deleteDownloaded,
  packIn,
  prefixOf,
  queueIn,
  readPack,
  readPersisted,
  savePersisted,
  userKey,
} from "./store";
import type { PackRecord } from "./store";
import { stopSync, syncNow, until } from "./sync";

export interface DownloadSummary {
  audioSkipped: number;
  audioCapped: boolean;
}

/** The outcome of a download that was no longer wanted. */
const NOTHING: DownloadSummary = { audioSkipped: 0, audioCapped: false };

/** Replaces the downloaded cards, then puts the changes that still wait back on top. */
async function replaceCards(
  userId: string,
  pack: SyncPack,
  record: PackRecord,
  alive: () => boolean,
): Promise<void> {
  await writeWhile(alive, async (tx) => {
    const cards = new Map(pack.cards.map((card) => [card.id, withoutLinks(card)]));
    for (const { op } of await queueIn(tx, userId)) {
      if (op.op !== "grammar_answer") {
        const next = applyOp(cards.get(op.card_id) ?? null, op);
        if (next === null) {
          cards.delete(op.card_id);
        } else {
          cards.set(op.card_id, next);
        }
      }
    }
    const gone = (await tx.list("cards", prefixOf(userId)))
      .map((row) => row.key.slice(prefixOf(userId).length))
      .filter((cardId) => !cards.has(cardId));
    await dropAudio(tx, userId, gone);
    await tx.delPrefix("cards", prefixOf(userId));
    for (const card of cards.values()) {
      await tx.put("cards", userKey(userId, card.id), card);
    }
    await tx.put("pack", prefixOf(userId), record);
  });
}

async function updatePack(
  userId: string,
  change: Partial<PackRecord>,
  alive: () => boolean,
): Promise<void> {
  await writeWhile(alive, async (tx) => {
    const held = await packIn(tx, userId);
    if (held !== null) {
      await tx.put("pack", prefixOf(userId), { ...held, ...change });
    }
  });
}

async function askToKeep(userId: string, alive: () => boolean): Promise<void> {
  if ((await readPersisted(userId)) === true) {
    return;
  }
  // Not every browser has the API, whatever the type says.
  const storage = (navigator as { storage?: { persist?: () => Promise<boolean> } }).storage;
  const granted = await storage?.persist?.().catch(() => false);
  await savePersisted(userId, granted === true, alive);
}

export async function downloadPack(
  api: ApiClient,
  userId: string,
  onProgress?: (done: number, total: number) => void,
): Promise<DownloadSummary> {
  // False once the download is deleted or the learner signs out: nothing more is stored.
  const alive = until(userId);
  await syncNow(api, userId);
  if (!alive()) {
    return NOTHING;
  }
  const previous = await readPack(userId);
  // Links only come with a full answer, so a missing file needs one.
  const complete = previous !== null && previous.audio_skipped === 0;
  const reply = await api.getSyncPack(complete ? previous.etag : null);
  const at = new Date(offlineEnv.now()).toISOString();
  if (!alive()) {
    return NOTHING;
  }
  await askToKeep(userId, alive);
  if (reply.status === "same") {
    await updatePack(userId, { downloaded_at: at }, alive);
    return {
      audioSkipped: previous?.audio_skipped ?? 0,
      audioCapped: previous?.audio_capped ?? false,
    };
  }
  const record: PackRecord = {
    // Kept only once the audio is in, so that a download cut short is done again in full.
    etag: null,
    cursor: reply.pack.cursor,
    generated_at: reply.pack.generated_at,
    downloaded_at: at,
    grammar: reply.pack.grammar,
    errors: reply.pack.errors,
    audio_skipped: 0,
    audio_capped: false,
  };
  await replaceCards(userId, reply.pack, record, alive);
  const audio = await storeAudio(userId, reply.pack.cards, alive, onProgress);
  await updatePack(
    userId,
    { etag: reply.etag, audio_skipped: audio.skipped, audio_capped: audio.capped },
    alive,
  );
  return { audioSkipped: audio.skipped, audioCapped: audio.capped };
}

export function deleteDownload(userId: string): Promise<void> {
  stopSync(userId);
  return deleteDownloaded(userId);
}
