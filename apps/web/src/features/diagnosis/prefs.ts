export const DIAGNOSIS_PREFS_KEY = "learn-ielts:diagnosis-prefs:v1";

export type TranscriptAfter = 0 | 1 | 2 | 3 | 4 | 5 | "never";
export const TRANSCRIPT_AFTER_OPTIONS: readonly TranscriptAfter[] = [0, 1, 2, 3, 4, 5, "never"];
export const DEFAULT_TRANSCRIPT_AFTER: TranscriptAfter = 2;

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function stored(): Record<string, unknown> {
  try {
    const text = storage()?.getItem(DIAGNOSIS_PREFS_KEY);
    const parsed: unknown = text === null || text === undefined ? null : JSON.parse(text);
    return typeof parsed === "object" && parsed !== null ? { ...parsed } : {};
  } catch {
    return {};
  }
}

function keep(change: Record<string, unknown>): void {
  try {
    storage()?.setItem(DIAGNOSIS_PREFS_KEY, JSON.stringify({ ...stored(), ...change }));
  } catch {
    // The choice then lasts for this page load only.
  }
}

export function readTranscriptAfter(): TranscriptAfter {
  const value = stored()["transcriptAfter"];
  return TRANSCRIPT_AFTER_OPTIONS.find((option) => option === value) ?? DEFAULT_TRANSCRIPT_AFTER;
}

export function writeTranscriptAfter(value: TranscriptAfter): void {
  keep({ transcriptAfter: value });
}

/** Whether the words the learner does not know go to "My words"; on until switched off. */
export function readAddUnknownWords(): boolean {
  return stored()["addUnknownWords"] !== false;
}

export function writeAddUnknownWords(value: boolean): void {
  keep({ addUnknownWords: value });
}

/** "never" is a choice of this device only; every other value is the one of the account. */
export function effectiveTranscriptAfter(account: number | undefined): TranscriptAfter {
  const device = readTranscriptAfter();
  if (device === "never") {
    return "never";
  }
  return TRANSCRIPT_AFTER_OPTIONS.find((option) => option === account) ?? device;
}

export function deviceNever(): boolean {
  return readTranscriptAfter() === "never";
}
