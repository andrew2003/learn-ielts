import type { ReviewRating } from "../../api/vocabulary";
import { oneEditApart } from "../collocations/phrase";

export const ANSWER_LIMIT_MS = 8000;
export const QUICK_MS = 5000;
export const PATCH_CHOICE_SLOW_MS = 15_000;
export const PHRASE_SLOW_MS = 10_000;

/** Up to `fastMs` an exact typed answer is "easy"; after `slowMs` it is "hard". */
export interface TypedTiming {
  fastMs: number;
  slowMs: number;
}

export const TYPE_BY_EAR: TypedTiming = { fastMs: 5000, slowMs: 15_000 };
export const PATCH_SENTENCE: TypedTiming = { fastMs: 8000, slowMs: 20_000 };

export type Verdict = "exact" | "almost" | "wrong";

const comparable = (text: string): string =>
  text.normalize("NFC").replaceAll("\u2019", "'").trim().replace(/\s+/gu, " ").toLowerCase();

export function judgeTyped(value: string, headword: string): Verdict {
  const given = comparable(value);
  const wanted = comparable(headword);
  if (given === wanted) {
    return "exact";
  }
  return oneEditApart(Array.from(given), Array.from(wanted)) ? "almost" : "wrong";
}

/** `timing` is null when the answer is not timed. */
export function typedRating(
  verdict: Verdict,
  elapsedMs: number,
  timing: TypedTiming | null,
): ReviewRating {
  if (verdict === "wrong") {
    return "again";
  }
  if (verdict === "almost") {
    return "hard";
  }
  if (timing === null) {
    return "good";
  }
  if (elapsedMs <= timing.fastMs) {
    return "easy";
  }
  return elapsedMs > timing.slowMs ? "hard" : "good";
}

/** A choice out of four is never "easy". */
export function choiceRating(
  correct: boolean,
  elapsedMs: number,
  timed: boolean,
  slowMs: number = QUICK_MS,
): ReviewRating {
  if (!correct) {
    return "again";
  }
  return timed && elapsedMs > slowMs ? "hard" : "good";
}
