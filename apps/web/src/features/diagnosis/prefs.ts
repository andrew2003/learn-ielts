export const DIAGNOSIS_PREFS_KEY = "learn-ielts:diagnosis-prefs:v1";

export type TranscriptAfter = 0 | 1 | 2 | 3 | "never";
export const TRANSCRIPT_AFTER_OPTIONS: readonly TranscriptAfter[] = [0, 1, 2, 3, "never"];
export const DEFAULT_TRANSCRIPT_AFTER: TranscriptAfter = 2;

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export function readTranscriptAfter(): TranscriptAfter {
  try {
    const text = storage()?.getItem(DIAGNOSIS_PREFS_KEY);
    const parsed: unknown = text === null || text === undefined ? null : JSON.parse(text);
    const value = (parsed as { transcriptAfter?: unknown } | null)?.transcriptAfter;
    return TRANSCRIPT_AFTER_OPTIONS.find((option) => option === value) ?? DEFAULT_TRANSCRIPT_AFTER;
  } catch {
    return DEFAULT_TRANSCRIPT_AFTER;
  }
}

export function writeTranscriptAfter(value: TranscriptAfter): void {
  try {
    storage()?.setItem(DIAGNOSIS_PREFS_KEY, JSON.stringify({ transcriptAfter: value }));
  } catch {
    // The choice then lasts for this page load only.
  }
}
