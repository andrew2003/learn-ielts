import type { ReviewRating } from "../../api/vocabulary";

export const ANSWER_LIMIT_MS = 8000;
export const QUICK_MS = 5000;

/** A choice out of four is never "easy". */
export function choiceRating(correct: boolean, elapsedMs: number, timed: boolean): ReviewRating {
  if (!correct) {
    return "again";
  }
  return timed && elapsedMs > QUICK_MS ? "hard" : "good";
}
