import type { DictationLevel, DictationScore } from "../../../api/learning";
import { hiddenIndexes, splitWords } from "./blanks";

export type MarkKind = "correct" | "missing" | "extra" | "misspelled" | "wrong_form";

export interface Mark {
  kind: MarkKind;
  expected?: string;
  typed?: string;
}

export interface DictationResult {
  score: DictationScore;
  marks: Mark[];
}

const CONTRACTIONS: Record<string, string> = {
  cannot: "can not",
  "can't": "can not",
  "won't": "will not",
  "shan't": "shall not",
};
const SUFFIXES: [string, string][] = [
  ["n't", " not"],
  ["'re", " are"],
  ["'ve", " have"],
  ["'ll", " will"],
  ["'m", " am"],
  ["'d", " would"],
  ["'s", " is"],
];

function clean(word: string): string {
  return word
    .toLowerCase()
    .replace(/[‘’ʼ`]/g, "'")
    .replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
}

/** Lower-case words without edge punctuation; contractions become the words they stand for. */
export function normalise(words: string[]): string[] {
  const out: string[] = [];
  for (const raw of words) {
    const word = clean(raw);
    if (word === "") {
      continue;
    }
    const fixed = CONTRACTIONS[word];
    if (fixed !== undefined) {
      out.push(...fixed.split(" "));
      continue;
    }
    const suffix = SUFFIXES.find(
      ([ending]) => word.endsWith(ending) && word.length > ending.length,
    );
    if (suffix === undefined) {
      out.push(word);
    } else {
      out.push(...`${word.slice(0, -suffix[0].length)}${suffix[1]}`.split(" "));
    }
  }
  return out;
}

function distance(a: string, b: string): number {
  let row = Array.from({ length: b.length + 1 }, (_value, index) => index);
  for (let i = 1; i <= a.length; i += 1) {
    const next = [i];
    for (let j = 1; j <= b.length; j += 1) {
      next.push(
        Math.min(
          (row[j] ?? 0) + 1,
          (next[j - 1] ?? 0) + 1,
          (row[j - 1] ?? 0) + (a[i - 1] === b[j - 1] ? 0 : 1),
        ),
      );
    }
    row = next;
  }
  return row[b.length] ?? 0;
}

function stem(word: string): string {
  for (const ending of ["ing", "ed", "es", "s"]) {
    if (word.endsWith(ending) && word.length - ending.length >= 2) {
      return word.slice(0, -ending.length);
    }
  }
  return word;
}

const hasDigit = (word: string) => /\d/.test(word);

function relation(expected: string, typed: string): "correct" | "wrong_form" | "misspelled" | null {
  if (expected === typed) {
    return "correct";
  }
  if (hasDigit(expected) || hasDigit(typed)) {
    return null;
  }
  if (stem(expected) === stem(typed)) {
    return "wrong_form";
  }
  const allowed = expected.length <= 5 ? 1 : 2;
  return distance(expected, typed) <= allowed ? "misspelled" : null;
}

const GAP = 1;
const MISMATCH = 2;
const NEAR = 0.5;

function pairCost(expected: string, typed: string): number | null {
  const kind = relation(expected, typed);
  if (kind === null) {
    return null;
  }
  return kind === "correct" ? 0 : NEAR;
}

/** Scores only the hidden part of the sentence; the typed text holds the hidden words in order. */
export function scoreDictation(
  expected: string,
  typed: string,
  level: DictationLevel,
): DictationResult {
  const words = splitWords(expected);
  const hidden = hiddenIndexes(words, level);
  const want = normalise(hidden.map((index) => words[index] ?? ""));
  const got = normalise(splitWords(typed));
  const rows = want.length;
  const cols = got.length;
  const cost: number[][] = Array.from({ length: rows + 1 }, () =>
    Array.from({ length: cols + 1 }, () => 0),
  );
  for (let i = 0; i <= rows; i += 1) {
    (cost[i] as number[])[0] = i * GAP;
  }
  for (let j = 0; j <= cols; j += 1) {
    (cost[0] as number[])[j] = j * GAP;
  }
  for (let i = 1; i <= rows; i += 1) {
    for (let j = 1; j <= cols; j += 1) {
      const near = pairCost(want[i - 1] ?? "", got[j - 1] ?? "");
      (cost[i] as number[])[j] = Math.min(
        (cost[i - 1]?.[j] ?? 0) + GAP,
        (cost[i]?.[j - 1] ?? 0) + GAP,
        (cost[i - 1]?.[j - 1] ?? 0) + (near ?? MISMATCH),
      );
    }
  }
  const marks: Mark[] = [];
  let i = rows;
  let j = cols;
  while (i > 0 || j > 0) {
    const here = cost[i]?.[j] ?? 0;
    const exp = want[i - 1];
    const typ = got[j - 1];
    if (i > 0 && j > 0 && exp !== undefined && typ !== undefined) {
      const near = pairCost(exp, typ);
      if (near !== null && here === (cost[i - 1]?.[j - 1] ?? 0) + near) {
        const kind = relation(exp, typ) ?? "misspelled";
        marks.push({ kind, expected: exp, typed: typ });
        i -= 1;
        j -= 1;
        continue;
      }
    }
    if (i > 0 && exp !== undefined && here === (cost[i - 1]?.[j] ?? 0) + GAP) {
      marks.push({ kind: "missing", expected: exp });
      i -= 1;
      continue;
    }
    if (j > 0 && typ !== undefined) {
      marks.push({ kind: "extra", typed: typ });
      j -= 1;
      continue;
    }
    if (exp !== undefined) {
      marks.push({ kind: "missing", expected: exp });
      i -= 1;
    }
  }
  marks.reverse();
  const count = (kind: MarkKind) => marks.filter((mark) => mark.kind === kind).length;
  const total = want.length;
  const correct = count("correct");
  return {
    marks,
    score: {
      total,
      correct,
      missing: count("missing"),
      extra: count("extra"),
      misspelled: count("misspelled"),
      wrong_form: count("wrong_form"),
      ratio: total === 0 ? 0 : correct / total,
    },
  };
}
