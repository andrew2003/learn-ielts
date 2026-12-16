import type { TranscriptSentence } from "../../../api/learning";

export const DRILL_KINDS = ["numbers", "names", "spelling", "traps", "accents"] as const;
export type DrillKind = (typeof DRILL_KINDS)[number];

export const ACCENTS = ["british", "american", "australian"] as const;
export type Accent = (typeof ACCENTS)[number];

export type LabelSource = "user" | "ai" | "import";

export interface AccentLabel {
  part: number;
  value: string;
  source: LabelSource;
}

/** One section as the drills see it. */
export interface DrillSource {
  sectionId: string;
  sectionTitle: string;
  aiMade: boolean;
  accents: AccentLabel[];
  /** Parts that have an audio link. */
  audioParts: number[];
  sentences: TranscriptSentence[];
}

interface ItemBase {
  id: string;
  sectionId: string;
  sentenceId: string;
  sectionTitle: string;
  aiMade: boolean;
  part: number;
  start_ms: number;
  end_ms: number;
  text: string;
}

type ItemData =
  | { kind: "numbers"; value: number }
  | { kind: "names"; name: string }
  | { kind: "spelling"; word: string }
  | { kind: "traps"; options: [string, string]; right: string }
  | { kind: "accents"; accent: Accent; labelSource: LabelSource };

export type DrillItem = ItemBase & ItemData;

export const MIN_ITEMS = 3;
export const MAX_ITEMS = 10;
const MAX_PER_PART = 2;
const ACCENT_MIN_WORDS = 6;

const UNITS = [
  "zero",
  "one",
  "two",
  "three",
  "four",
  "five",
  "six",
  "seven",
  "eight",
  "nine",
  "ten",
  "eleven",
  "twelve",
  "thirteen",
  "fourteen",
  "fifteen",
  "sixteen",
  "seventeen",
  "eighteen",
  "nineteen",
];
const TENS = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const NUMBER_WORDS = new Set([...UNITS, ...TENS, "hundred", "thousand"]);
const ORDINALS =
  /^(first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|\w+teenth|\w+ieth)$/;
const MAGNITUDES = /^(hundred|thousand|million|billion)s?$/;
const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];
const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const NOT_NAMES = new Set([
  ...MONTHS,
  ...DAYS,
  "English",
  "British",
  "American",
  "Australian",
  "Mrs",
  "Miss",
  "Prof",
  "Sir",
]);
const TITLES = /^(Dr|Mr|Mrs|Ms|Prof|St)\.$/;

const MONTH_ALT = MONTHS.join("|");
/** Times, dates, and digit groups that are not one clean number. */
const UNCLEAN = [
  /\d[:/]\d/,
  /\d(st|nd|rd|th)\b/i,
  /\d[ -]\d/,
  new RegExp(`\\d\\s+(of\\s+)?(${MONTH_ALT})\\b`),
  new RegExp(`\\b(${MONTH_ALT})\\s+(the\\s+)?\\d`),
];

const NUMBER = `(?:\\d[\\d,]*(?:\\.\\d+)?|${[...NUMBER_WORDS].join("|")})`;
const HOUR = `(?:\\d{1,2}|${UNITS.slice(1, 13).join("|")})`;
const bounded = (pattern: string) =>
  new RegExp(`(?<![\\p{L}\\p{N}])${pattern}(?![\\p{L}\\p{N}])`, "iu");
/** A number that goes on as a fraction, a decimal in words or money: its first word is not the answer. */
const RUNS_ON = [
  bounded(`(?:half|quarter)\\s+(?:past|to)\\s+${HOUR}`),
  bounded(`${NUMBER}[\\s-]+and[\\s-]+(?:a|three)[\\s-]+(?:half|quarters?)`),
  bounded(`${NUMBER}\\s+point\\s+${NUMBER}`),
  bounded(`${NUMBER}\\s+(?:pounds?|dollars?|euros?)\\s+(?:and\\s+)?${NUMBER}`),
  bounded(`${NUMBER}[\\s-]+(?:quarters|thirds)`),
];

function below100(words: string[], at: number): [number, number] | null {
  const word = words[at] ?? "";
  const unit = UNITS.indexOf(word);
  if (unit >= 0) {
    return [unit, at + 1];
  }
  const ten = TENS.indexOf(word);
  if (ten < 0) {
    return null;
  }
  const value = (ten + 2) * 10;
  const next = UNITS.indexOf(words[at + 1] ?? "");
  return next >= 1 && next <= 9 ? [value + next, at + 2] : [value, at + 1];
}

function below1000(words: string[], at: number): [number, number] | null {
  let lead = below100(words, at);
  if (words[at] === "hundred") {
    lead = [1, at];
  } else if (words[at] === "a" && words[at + 1] === "hundred") {
    lead = [1, at + 1];
  }
  if (lead === null || words[lead[1]] !== "hundred" || lead[0] === 0) {
    return lead;
  }
  const value = lead[0] * 100;
  const after = lead[1] + 1;
  const rest = below100(words, words[after] === "and" ? after + 1 : after);
  return rest === null || rest[0] === 0 ? [value, after] : [value + rest[0], rest[1]];
}

/** The value of a phrase that is one number in words, up to 999,999. */
export function parseNumberWords(phrase: string): number | null {
  const words = phrase
    .toLowerCase()
    .trim()
    .split(/[\s-]+/);
  const head: [number, number] | null =
    words[0] === "thousand"
      ? [1, 0]
      : words[0] === "a" && words[1] === "thousand"
        ? [1, 1]
        : below1000(words, 0);
  if (head === null) {
    return null;
  }
  let [value, at] = head;
  if (words[at] === "thousand" && value > 0 && value < 1000) {
    value *= 1000;
    at += 1;
    const rest = below1000(words, words[at] === "and" ? at + 1 : at);
    if (rest !== null && rest[0] > 0 && rest[0] < 1000) {
      value += rest[0];
      at = rest[1];
    }
  }
  return at === words.length && value <= 999_999 ? value : null;
}

interface Token {
  word: string;
  /** Punctuation follows, so a phrase cannot run on. */
  stops: boolean;
}

function numberTokens(text: string): Token[] {
  return text.split(/\s+/).flatMap((raw) => {
    const word = raw.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "").toLowerCase();
    const stops = /[^\p{L}\p{N}]$/u.test(raw);
    const pieces = word.split("-");
    const isCompound = pieces.length > 1 && pieces.every((piece) => NUMBER_WORDS.has(piece));
    return (isCompound ? pieces : [word]).map((piece, index, all) => ({
      word: piece,
      stops: stops && index === all.length - 1,
    }));
  });
}

/** The first number of the sentence, or `null` when there is none or it is not a clean one. */
function firstNumber(text: string): number | null {
  if ([...UNCLEAN, ...RUNS_ON].some((pattern) => pattern.test(text))) {
    return null;
  }
  const tokens = numberTokens(text);
  for (const [at, token] of tokens.entries()) {
    const digits = /^\d[\d,]*(\.\d+)?$/.test(token.word);
    if (!digits && !NUMBER_WORDS.has(token.word)) {
      if (/\d/.test(token.word)) {
        return null;
      }
      continue;
    }
    let value: number | null = digits ? Number(token.word.replaceAll(",", "")) : null;
    let end = at + 1;
    if (!digits) {
      let last = at;
      while (!(tokens[last]?.stops ?? true)) {
        const next = tokens[last + 1]?.word ?? "";
        if (next !== "and" && !NUMBER_WORDS.has(next)) {
          break;
        }
        last += 1;
      }
      for (end = last + 1; end > at; end -= 1) {
        value = parseNumberWords(
          tokens
            .slice(at, end)
            .map((item) => item.word)
            .join(" "),
        );
        if (value !== null) {
          break;
        }
      }
    }
    const next = tokens[end - 1]?.stops === true ? "" : (tokens[end]?.word ?? "");
    const runsOn =
      NUMBER_WORDS.has(next) || ORDINALS.test(next) || (digits && MAGNITUDES.test(next));
    return runsOn || MAGNITUDES.test(next) ? null : value;
  }
  return null;
}

function edges(word: string): string {
  return word.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
}

/** A word shaped like a name; `word` has its edge punctuation removed. */
function isNameShaped(word: string): boolean {
  return (
    word.length >= 3 &&
    /^\p{Lu}[\p{L}'’-]*$/u.test(word) &&
    /\p{Ll}/u.test(word) &&
    !/^I['’]/.test(word) &&
    !NOT_NAMES.has(word)
  );
}

const nameWord = (raw: string): string => edges(raw).replace(/['’]s$/, "");

function firstName(text: string): string | null {
  const raw = text.split(/\s+/).filter((word) => word !== "");
  for (let at = 1; at < raw.length; at += 1) {
    const previous = raw[at - 1] ?? "";
    if (/[.!?]["'’”)]?$/.test(previous) && !TITLES.test(previous)) {
      continue;
    }
    const word = nameWord(raw[at] ?? "");
    if (isNameShaped(word)) {
      return word;
    }
  }
  return null;
}

const TYPED_TITLE = /^(?:dr|mr|mrs|ms|prof|miss|sir|st)$/i;

/** Right when the typed words are names that stand next to each other in the sentence. */
function isNameOf(text: string, answer: string): boolean {
  const typed = answer
    .split(/\s+/)
    .map(nameWord)
    .filter((word) => word !== "");
  if (typed.length > 1 && TYPED_TITLE.test(typed[0] ?? "")) {
    typed.shift();
  }
  const words = text
    .split(/\s+/)
    .map(nameWord)
    .filter((word) => word !== "");
  return (
    typed.length > 0 &&
    words.some((_, start) =>
      typed.every((word, offset) => {
        const said = words[start + offset];
        return (
          said !== undefined && isNameShaped(said) && said.toLowerCase() === word.toLowerCase()
        );
      }),
    )
  );
}

const SPELLED = /(?<![\p{L}\p{N}'’])\p{Lu}(?![\p{L}\p{N}])(?:[-. ]+\p{Lu}(?![\p{L}\p{N}]))+/gu;

// "B-E-double N" spells two letters: the run alone would give a wrong key.
const REPEATED_LETTER = /(?<!\p{L})(?:double|triple)[-,.\s]+\p{L}(?![\p{L}\p{N}])/iu;

function spelledWord(text: string): string | null {
  if (REPEATED_LETTER.test(text)) {
    return null;
  }
  for (const match of text.matchAll(SPELLED)) {
    const letters = match[0].replace(/[-. ]/g, "");
    if (letters.length >= 3 && letters.length <= 12) {
      return letters;
    }
  }
  return null;
}

const CUE =
  /^(?:(?:no(?!\s+(?:problem|worries|thanks|need|idea))|sorry|i mean|actually|wait|rather|oh)(?![\p{L}'’])\s*)+/iu;
/** A side made only of these is small talk, not something that gets corrected. */
const FILLER_ONLY =
  /^(?:(?:yes|no|oh|well|ok|okay|right|so|sure|great|thanks|thank you|hello|hi)(?![\p{L}'’])\s*)+$/iu;

const wordCount = (text: string): number => text.split(/\s+/).filter((word) => word !== "").length;

/** "Tuesday, sorry, Wednesday": the words before and after a correction cue. */
function correction(text: string): [string, string] | null {
  for (const sentence of text.split(/[.!?]+/)) {
    const pieces = sentence
      .split(/[,;:—–]|\s-\s/)
      .map((piece) => piece.trim())
      .filter((piece) => piece !== "");
    for (let at = 1; at < pieces.length; at += 1) {
      const cue = CUE.exec(pieces[at] ?? "");
      if (cue === null) {
        continue;
      }
      let after = (pieces[at] ?? "").slice(cue[0].length).trim();
      for (let next = at + 1; after === "" && next < pieces.length; next += 1) {
        after = (pieces[next] ?? "").replace(CUE, "").trim();
      }
      const before = pieces[at - 1] ?? "";
      const short = (side: string) => wordCount(side) >= 1 && wordCount(side) <= 3;
      if (
        CUE.exec(before) === null &&
        !FILLER_ONLY.test(before) &&
        short(before) &&
        short(after) &&
        before.toLowerCase() !== after.toLowerCase()
      ) {
        return [before, after];
      }
    }
  }
  return null;
}

function extract(source: DrillSource, data: (sentence: TranscriptSentence) => ItemData | null) {
  return source.sentences.flatMap((sentence): DrillItem[] => {
    const found = source.audioParts.includes(sentence.part) ? data(sentence) : null;
    if (found === null || sentence.end_ms <= sentence.start_ms) {
      return [];
    }
    return [
      {
        ...found,
        id: `${source.sectionId}:${sentence.id}`,
        sectionId: source.sectionId,
        sentenceId: sentence.id,
        sectionTitle: source.sectionTitle,
        aiMade: source.aiMade,
        part: sentence.part,
        start_ms: sentence.start_ms,
        end_ms: sentence.end_ms,
        text: sentence.text,
      },
    ];
  });
}

export function extractNumbers(source: DrillSource): DrillItem[] {
  return extract(source, ({ text }) => {
    const value = firstNumber(text);
    return value === null ? null : { kind: "numbers", value };
  });
}

export function extractNames(source: DrillSource): DrillItem[] {
  return extract(source, ({ text }) => {
    const name = firstName(text);
    return name === null ? null : { kind: "names", name };
  });
}

export function extractSpelling(source: DrillSource): DrillItem[] {
  return extract(source, ({ text }) => {
    const word = spelledWord(text);
    return word === null ? null : { kind: "spelling", word };
  });
}

export function extractTraps(source: DrillSource): DrillItem[] {
  return extract(source, ({ text }) => {
    const sides = correction(text);
    return sides === null ? null : { kind: "traps", options: sides, right: sides[1] };
  });
}

export function extractAccents(source: DrillSource): DrillItem[] {
  return extract(source, ({ part, text }) => {
    const label = source.accents.find((entry) => entry.part === part);
    const accent = ACCENTS.find((value) => value === label?.value);
    if (label === undefined || accent === undefined || wordCount(text) < ACCENT_MIN_WORDS) {
      return null;
    }
    return { kind: "accents", accent, labelSource: label.source };
  });
}

export const EXTRACTORS: Record<DrillKind, (source: DrillSource) => DrillItem[]> = {
  numbers: extractNumbers,
  names: extractNames,
  spelling: extractSpelling,
  traps: extractTraps,
  accents: extractAccents,
};

function seeded(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4_294_967_296;
  };
}

function shuffle<T>(values: readonly T[], random: () => number): T[] {
  const out = [...values];
  for (let at = out.length - 1; at > 0; at -= 1) {
    const other = Math.floor(random() * (at + 1));
    [out[at], out[other]] = [out[other] as T, out[at] as T];
  }
  return out;
}

/** A session in random order; empty when there is not enough to start one. */
export function buildSession(
  items: readonly DrillItem[],
  seed: number,
  size: number = MAX_ITEMS,
): DrillItem[] {
  const random = seeded(seed);
  const perPart = new Map<string, number>();
  const used = new Set<string>();
  const chosen: DrillItem[] = [];
  const overLimit: DrillItem[] = [];
  const take = (item: DrillItem) => {
    used.add(item.sentenceId);
    chosen.push(
      item.kind === "traps" && random() < 0.5
        ? { ...item, options: [item.options[1], item.options[0]] }
        : item,
    );
  };
  for (const item of shuffle(items, random)) {
    const part = `${item.sectionId}:${String(item.part)}`;
    const count = perPart.get(part) ?? 0;
    if (chosen.length >= size || used.has(item.sentenceId)) {
      continue;
    }
    if (count >= MAX_PER_PART) {
      overLimit.push(item);
      continue;
    }
    perPart.set(part, count + 1);
    take(item);
  }
  // A test with few parts still gets a session: the part limit gives way, up to the minimum.
  for (const item of overLimit) {
    if (chosen.length < MIN_ITEMS && !used.has(item.sentenceId)) {
      take(item);
    }
  }
  return chosen.length < MIN_ITEMS ? [] : chosen;
}

function typedNumber(answer: string): number | null {
  const text = answer.trim().replace(/^[£$€]\s*|\s*%$/g, "");
  return /^\d[\d,]*(\.\d+)?$/.test(text)
    ? Number(text.replaceAll(",", ""))
    : parseNumberWords(text);
}

export function checkAnswer(item: DrillItem, answer: string): boolean {
  switch (item.kind) {
    case "numbers":
      return typedNumber(answer) === item.value;
    case "names":
      return isNameOf(item.text, answer);
    case "spelling":
      return answer.replace(/[\s.-]/g, "").toUpperCase() === item.word.toUpperCase();
    case "traps":
      return answer === item.right;
    case "accents":
      return answer === item.accent;
  }
}

export function nameHint(name: string): { first: string; length: number } {
  return { first: name.charAt(0), length: name.length };
}
