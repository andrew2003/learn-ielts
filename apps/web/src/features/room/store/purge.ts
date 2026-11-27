import { clearUserLeases } from "./lease";
import { roomDb } from "./db";

/** Everything this device kept for one user: answers, counters, audio and the tab's tokens. */
export async function purgeUser(userId: string): Promise<void> {
  clearUserLeases(userId);
  await roomDb.delPrefix("ops", `a|${userId}|`);
  await roomDb.delPrefix("ops", `o|${userId}|`);
  await roomDb.delPrefix("meta", `${userId}|`);
  await roomDb.delPrefix("audio", `${userId}|`);
}
