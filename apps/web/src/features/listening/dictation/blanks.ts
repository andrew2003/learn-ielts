import type { DictationLevel } from "../../../api/learning";

const MIN_LONG = 3;

/** The words of a sentence as the learner sees them: split on spaces, punctuation kept. */
export function splitWords(sentence: string): string[] {
  return sentence.split(/\s+/).filter((word) => word !== "");
}

function letters(word: string): number {
  return (word.match(/[\p{L}\p{N}]/gu) ?? []).length;
}

function longest(words: string[], candidates: number[], count: number): number[] {
  return [...candidates]
    .sort((x, y) => letters(words[y] ?? "") - letters(words[x] ?? "") || x - y)
    .slice(0, count)
    .sort((x, y) => x - y);
}

/** Positions of the words the learner has to type at a level. */
export function hiddenIndexes(words: string[], level: DictationLevel): number[] {
  const all = words.map((_word, index) => index);
  if (all.length === 0) {
    return [];
  }
  if (level === "full" || all.length === 1) {
    return all;
  }
  if (level === "half") {
    return all.slice(Math.floor(all.length / 2));
  }
  const long = all.filter((index) => letters(words[index] ?? "") >= MIN_LONG);
  return longest(words, long.length > 0 ? long : all, long.length > 0 ? 2 : 1);
}
