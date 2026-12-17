import type { Collocation } from "../../api/collocations";
import type { LocalizedText } from "../../api/vocabulary";
import {
  blanked,
  isAccepted,
  isClose,
  isDeterminer,
  phraseInSentence,
  rangesInSentence,
  tokens,
  wholeWord,
} from "./phrase";
import type { Range } from "./phrase";

export const PRACTICE_KINDS = ["hunt", "fix", "fill", "write"] as const;
export type PracticeKind = (typeof PRACTICE_KINDS)[number];

export interface Exercise {
  id: string;
  phrase: string;
  accepted: string[];
  meaning: LocalizedText;
  /** `hunt`: the sentence as it is; `fill`: with the phrase blanked. */
  sentence: string | null;
  wrong: string | null;
}

const hasMeaning = (meaning: LocalizedText): boolean =>
  (meaning.vi ?? "") !== "" || (meaning.en ?? "") !== "";

/** The question of one kind about a phrase, or none when the phrase has nothing to ask it with. */
export function exerciseFor(kind: PracticeKind, item: Collocation): Exercise | null {
  const accepted = [item.phrase, ...item.variants];
  const sentences = item.contexts.map((context) => context.sentence);
  const base: Exercise = {
    id: item.id,
    phrase: item.phrase,
    accepted,
    meaning: item.meaning,
    sentence: null,
    wrong: null,
  };
  if (kind === "hunt") {
    const sentence = sentences.find((text) =>
      accepted.some((phrase) => rangesInSentence(phrase, text) !== null),
    );
    return sentence === undefined ? null : { ...base, sentence };
  }
  if (kind === "fix") {
    return item.wrong_pairing === null ? null : { ...base, wrong: item.wrong_pairing };
  }
  if (kind === "fill") {
    const sentence = sentences.map((text) => blanked(text, accepted)).find((text) => text !== null);
    return sentence === undefined && !hasMeaning(item.meaning)
      ? null
      : { ...base, sentence: sentence ?? null };
  }
  return base;
}

export interface SentenceWord {
  text: string;
  /** What comes before it since the previous word. */
  before: string;
  from: number;
  to: number;
  determiner: boolean;
}

const APOSTROPHE = /^['\u2019]$/;

/** Whole words: the matcher also cuts a word at a letter outside English ("caf|é", "na|ï|ve"). */
function wordRanges(sentence: string): Range[] {
  const found: Range[] = [];
  for (const token of tokens(sentence)) {
    const [from, to] = wholeWord(sentence, token.range);
    const last = found.at(-1);
    if (last !== undefined && (from < last[1] || APOSTROPHE.test(sentence.slice(last[1], from)))) {
      last[1] = Math.max(last[1], to);
    } else {
      found.push([from, to]);
    }
  }
  return found;
}

export function sentenceWords(sentence: string): { words: SentenceWord[]; rest: string } {
  let last = 0;
  const words = wordRanges(sentence).map(([from, to]) => {
    const text = sentence.slice(from, to);
    const word = {
      text,
      before: sentence.slice(last, from),
      from,
      to,
      determiner: isDeterminer(text.toLowerCase()),
    };
    last = to;
    return word;
  });
  return { words, rest: sentence.slice(last) };
}

/** Right when every word of the phrase is chosen and any other chosen word is a determiner between them. */
export function huntRight(exercise: Exercise, chosen: ReadonlySet<number>): boolean {
  const sentence = exercise.sentence ?? "";
  const { words } = sentenceWords(sentence);
  return exercise.accepted.some((phrase) => {
    const ranges = rangesInSentence(phrase, sentence) ?? [];
    const wanted = words.flatMap((word, index) =>
      ranges.some(([from, to]) => word.from < to && word.to > from) ? [index] : [],
    );
    const first = wanted[0] ?? 0;
    const last = wanted.at(-1) ?? 0;
    return (
      wanted.length > 0 &&
      wanted.every((index) => chosen.has(index)) &&
      [...chosen].every(
        (index) =>
          wanted.includes(index) ||
          (index > first && index < last && words[index]?.determiner === true),
      )
    );
  });
}

export type Verdict = "right" | "almost" | "wrong";

export function judge(
  kind: Exclude<PracticeKind, "hunt">,
  exercise: Exercise,
  value: string,
): Verdict {
  if (kind === "write") {
    return exercise.accepted.some((phrase) => phraseInSentence(phrase, value)) ? "right" : "wrong";
  }
  if (isAccepted(value, exercise.accepted)) {
    return "right";
  }
  return isClose(value, exercise.accepted) ? "almost" : "wrong";
}
