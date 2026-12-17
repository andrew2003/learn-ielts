import { useCallback, useRef, useState } from "react";

import type { ReviewRating } from "../../api/vocabulary";
import { systemClock } from "../import/review/audio-env";
import { judgeTyped, typedRating } from "./rate";
import type { TypedTiming } from "./rate";
import type { GameProps } from "./types";
import type { TypedAnswer } from "./TypedResult";

interface TypedInput {
  headword: string;
  /** Null until the clock of the question has started. */
  startedAt: number | null;
  counting: boolean;
  timing: TypedTiming;
  onAnswer: GameProps["onAnswer"];
  onRerate: GameProps["onRerate"];
}

export function useTypedAnswer(input: TypedInput) {
  const { headword, startedAt, counting, timing, onAnswer, onRerate } = input;
  const [answer, setAnswer] = useState<TypedAnswer | null>(null);
  const answered = useRef(false);

  const submit = useCallback(
    (value: string) => {
      if (answered.current || startedAt === null) {
        return;
      }
      answered.current = true;
      const elapsed = Math.max(systemClock.now() - startedAt, 0);
      const verdict = judgeTyped(value, headword);
      const rating = typedRating(verdict, elapsed, counting ? timing : null);
      setAnswer({ value, verdict, rating });
      onAnswer({ rating, elapsed_ms: elapsed, correct: verdict === "exact" });
    },
    [headword, startedAt, counting, timing, onAnswer],
  );

  const rerate = useCallback(
    (rating: ReviewRating) => {
      setAnswer((current) => (current === null ? null : { ...current, rating }));
      onRerate(rating);
    },
    [onRerate],
  );

  return { answer, submit, rerate };
}
