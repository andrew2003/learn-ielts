import { useCallback, useState } from "react";

import { readPrefs, writePrefs } from "./prefs";
import type { ErrorBookPrefs } from "./prefs";

/** The learner's error-book choices kept on this device. */
export function useErrorBookPrefs() {
  const [prefs, setPrefs] = useState<ErrorBookPrefs>(readPrefs);
  const update = useCallback((change: (current: ErrorBookPrefs) => ErrorBookPrefs) => {
    const next = change(readPrefs());
    writePrefs(next);
    setPrefs(next);
  }, []);
  return { prefs, update };
}
