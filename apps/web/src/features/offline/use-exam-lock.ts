import { useEffect } from "react";

import { remainingOf } from "../room/clock";
import type { ClockBase } from "../room/clock";
import { offlineEnv } from "./env";
import { clearExam, markExam } from "./store";

/** Past the clock, because the server closes an attempt a little later. */
const GRACE_MS = 10 * 60_000 + 15_000;
/** For an exam whose remaining time is not known. */
const UNKNOWN_MS = 2 * 60 * 60_000;

/**
 * Remembers on this device that an exam is open, so that words, grammar and the error book stay
 * locked even when the server cannot be asked.
 */
export function useExamLock(
  userId: string,
  attemptId: string,
  exam: boolean,
  closed: boolean,
  clock: ClockBase | null,
): void {
  useEffect(() => {
    if (closed) {
      void clearExam(userId, attemptId);
    } else if (exam) {
      const left = clock === null ? UNKNOWN_MS : remainingOf(clock);
      void markExam(userId, attemptId, offlineEnv.now() + left + GRACE_MS);
    }
  }, [userId, attemptId, exam, closed, clock]);
}
