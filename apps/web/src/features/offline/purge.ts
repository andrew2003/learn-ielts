import { clearOutbox } from "../vocab/outbox";
import { deleteDownloaded, deleteEverything, forgetMe } from "./store";
import { stopSync } from "./sync";

/** The session is gone: the copy goes, what still waits to be sent stays. */
export async function purgeDownloaded(userId: string): Promise<void> {
  stopSync(userId);
  await deleteDownloaded(userId);
  await forgetMe(userId);
}

/** Signing out: nothing of this learner stays, also what was never sent. */
export async function purgeAll(userId: string): Promise<void> {
  stopSync(userId);
  await deleteEverything(userId);
  clearOutbox(userId);
}
