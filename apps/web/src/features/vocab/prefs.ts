import { useCallback, useState } from "react";

export const VOCAB_PREFS_KEY = "learn-ielts:vocab-prefs:v1";

export interface VocabPrefs {
  games: boolean;
  timer: boolean;
}

export function readVocabPrefs(): VocabPrefs {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(VOCAB_PREFS_KEY) ?? "null");
    const data = (typeof parsed === "object" && parsed !== null ? parsed : {}) as Record<
      string,
      unknown
    >;
    return { games: data["games"] !== false, timer: data["timer"] !== false };
  } catch {
    return { games: true, timer: true };
  }
}

export function useVocabPrefs() {
  const [prefs, setPrefs] = useState(readVocabPrefs);
  const update = useCallback((change: Partial<VocabPrefs>) => {
    const next = { ...readVocabPrefs(), ...change };
    try {
      localStorage.setItem(VOCAB_PREFS_KEY, JSON.stringify(next));
    } catch {
      // The choice then lasts for this page load only.
    }
    setPrefs(next);
  }, []);
  return { prefs, update };
}
