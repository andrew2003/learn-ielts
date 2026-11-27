export const CONSENT_VERSION = 1;

function key(userId: string): string {
  return `learn-ielts:ai-consent:v1:${userId}`;
}

export function hasAiConsent(storage: Storage, userId: string): boolean {
  try {
    const parsed: unknown = JSON.parse(storage.getItem(key(userId)) ?? "null");
    return (
      typeof parsed === "object" &&
      parsed !== null &&
      (parsed as { version?: unknown }).version === CONSENT_VERSION
    );
  } catch {
    return false;
  }
}

export function giveAiConsent(storage: Storage, userId: string, now: Date = new Date()): void {
  try {
    storage.setItem(
      key(userId),
      JSON.stringify({ version: CONSENT_VERSION, at: now.toISOString() }),
    );
  } catch {
    // Without storage the notice is shown again next time.
  }
}
