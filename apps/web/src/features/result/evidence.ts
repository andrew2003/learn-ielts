import type { AttemptResult } from "../../api/practice";

const MAX_SENTENCE = 500;

const escaped = (text: string): string => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** The first evidence sentence that holds the word as a whole word. */
export function evidenceSentence(result: AttemptResult, word: string): string | null {
  const whole = new RegExp(`(?<![\\p{L}\\p{N}])${escaped(word)}(?![\\p{L}\\p{N}])`, "iu");
  for (const row of result.questions) {
    const found = row.evidence?.text
      .split(/(?<=[.!?])\s+/)
      .find((sentence) => whole.test(sentence) && sentence.length <= MAX_SENTENCE);
    if (found !== undefined) {
      return found.trim();
    }
  }
  return null;
}
