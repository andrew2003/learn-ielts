// Whether the words of a phrase are in a sentence, allowing English endings, and where they are.
// The same rules as the server (`crates/common`, phrase matching).

const DETERMINERS = new Set(["a", "an", "the", "my", "your", "his", "her", "its", "our", "their"]);
const IRREGULAR = [
  "be am is are was were been being",
  "become became becoming",
  "break broke broken",
  "bring brought",
  "build built",
  "buy bought",
  "catch caught",
  "choose chose chosen choosing",
  "come came coming",
  "do does did done doing",
  "draw drew drawn",
  "drive drove driven driving",
  "fall fell fallen",
  "feel felt",
  "find found",
  "get got gotten getting",
  "give gave given giving",
  "go goes went gone",
  "grow grew grown",
  "have has had having",
  "hold held",
  "keep kept",
  "know knew known",
  "lead led",
  "leave left leaving",
  "lose lost losing",
  "make made making",
  "meet met",
  "pay paid",
  "put putting",
  "rise rose risen rising",
  "run ran running",
  "say said",
  "see saw seen",
  "sell sold",
  "send sent",
  "set setting",
  "sit sat sitting",
  "spend spent",
  "stand stood",
  "take took taken taking",
  "teach taught",
  "tell told",
  "think thought",
  "wear wore worn",
  "win won winning",
  "write wrote written writing",
].map((group) => group.split(" "));

/** Positions in the text, as `slice` takes them. */
export type Range = [number, number];

export interface Token {
  text: string;
  range: Range;
}

/** Lower-case English words and numbers, each with at most one ending after an apostrophe. */
export function tokens(text: string): Token[] {
  const chars: { c: string; from: number; to: number }[] = [];
  let at = 0;
  for (const original of text) {
    const to = at + original.length;
    for (const lower of original.toLowerCase()) {
      chars.push({ c: lower === "\u2019" ? "'" : lower, from: at, to });
    }
    at = to;
  }
  const is = (index: number, pattern: RegExp) => pattern.test(chars[index]?.c ?? "");
  const found: Token[] = [];
  let index = 0;
  while (index < chars.length) {
    if (!is(index, /^[a-z0-9]$/)) {
      index += 1;
      continue;
    }
    const start = index;
    while (is(index, /^[a-z0-9]$/)) {
      index += 1;
    }
    if (is(index, /^'$/) && is(index + 1, /^[a-z]$/)) {
      index += 1;
      while (is(index, /^[a-z]$/)) {
        index += 1;
      }
    }
    const part = chars.slice(start, index);
    found.push({
      text: part.map((item) => item.c).join(""),
      range: [part[0]?.from ?? 0, part[part.length - 1]?.to ?? 0],
    });
  }
  return found;
}

export const words = (text: string): string[] => tokens(text).map((token) => token.text);

export const isDeterminer = (word: string): boolean => DETERMINERS.has(word);

/** The word with its regular and irregular endings. */
function forms(word: string): Set<string> {
  const found = new Set(
    ["", "s", "es", "ed", "ing", "d", "r", "st", "er", "est"].map((ending) => word + ending),
  );
  if (word.endsWith("e")) {
    found.add(`${word.slice(0, -1)}ing`);
  }
  if (word.endsWith("y")) {
    found.add(`${word.slice(0, -1)}ies`);
    found.add(`${word.slice(0, -1)}ied`);
  }
  const last = word.at(-1) ?? "";
  const before = word.at(-2) ?? "";
  const vowel = (c: string) => "aeiou".includes(c);
  if (word.length > 2 && !(vowel(last) || "wxy".includes(last)) && vowel(before)) {
    found.add(`${word}${last}ed`);
    found.add(`${word}${last}ing`);
  }
  for (const group of IRREGULAR) {
    if (group.includes(word)) {
      for (const form of group) {
        found.add(form);
      }
    }
  }
  return found;
}

const sameWord = (a: string, b: string): boolean => forms(b).has(a) || forms(a).has(b);

/** The words of the phrase that a sentence must hold: determiners aside. */
const wanted = (phrase: string): string[] => words(phrase).filter((word) => !isDeterminer(word));

/** Every word of the phrase is in the sentence; a word of the sentence serves only once. */
export function phraseInSentence(phrase: string, sentence: string): boolean {
  const need = wanted(phrase);
  const free = words(sentence);
  for (const word of need) {
    const index = free.findIndex((token) => sameWord(word, token));
    if (index < 0) {
      return false;
    }
    free.splice(index, 1);
  }
  return need.length > 0;
}

/** The places in `found` of the closest words that make up the phrase, among the free ones. */
function closest(need: string[], found: Token[], free: boolean[]): number[] | null {
  let best: number[] | null = null;
  const span = (places: number[]) => (places.at(-1) ?? 0) - (places[0] ?? 0);
  for (let start = 0; start < found.length; start += 1) {
    const missing = [...need];
    const picked: number[] = [];
    for (let at = start; at < found.length; at += 1) {
      const text = found[at]?.text ?? "";
      const index = free[at] === true ? missing.findIndex((word) => sameWord(word, text)) : -1;
      if (index >= 0) {
        missing.splice(index, 1);
        picked.push(at);
      } else if (at === start) {
        break;
      }
      if (missing.length === 0) {
        break;
      }
    }
    if (missing.length === 0 && (best === null || span(picked) < span(best))) {
      best = picked;
    }
  }
  return best;
}

const WORD_PART = /^[\p{Alphabetic}\p{N}\u0300-\u036f]$/u;

/** Widened to the whole word of the original text: a letter outside English is not in a token. */
export function wholeWord(text: string, [from, to]: Range): Range {
  let start = from;
  const before = Array.from(text.slice(0, from)).reverse();
  for (const c of before) {
    if (!WORD_PART.test(c)) {
      break;
    }
    start -= c.length;
  }
  let end = to;
  for (const c of text.slice(to)) {
    if (!WORD_PART.test(c)) {
      break;
    }
    end += c.length;
  }
  return [start, end];
}

/** The parts of `sentence` that hold the words of the phrase, every time it is there, in order. */
export function rangesInSentence(phrase: string, sentence: string): Range[] | null {
  const need = wanted(phrase);
  if (need.length === 0) {
    return null;
  }
  const found = tokens(sentence);
  const free = found.map(() => true);
  const places: number[] = [];
  for (let next = closest(need, found, free); next !== null; next = closest(need, found, free)) {
    for (const at of next) {
      free[at] = false;
      places.push(at);
    }
  }
  places.sort((a, b) => a - b);
  const ranges: Range[] = [];
  for (const at of places) {
    const token = found[at];
    if (token === undefined) {
      continue;
    }
    const range = wholeWord(sentence, token.range);
    const last = ranges.at(-1);
    if (last !== undefined && range[0] < last[1]) {
      last[1] = Math.max(last[1], range[1]);
    } else {
      ranges.push(range);
    }
  }
  return ranges.length === 0 ? null : ranges;
}

export const BLANK = "____";

/** The sentence with every word of any accepted way to say the phrase blanked, or none. */
export function blanked(sentence: string, accepted: readonly string[]): string | null {
  const ranges = accepted
    .flatMap((phrase) => rangesInSentence(phrase, sentence) ?? [])
    .sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  if (ranges.length === 0) {
    return null;
  }
  let out = "";
  let from = 0;
  for (const [start, end] of ranges) {
    if (start >= from) {
      out += sentence.slice(from, start) + BLANK;
    }
    from = Math.max(from, end);
  }
  return out + sentence.slice(from);
}

/** A typed phrase as the server compares it. */
export function typed(text: string): string {
  return text
    .replaceAll("\u2019", "'")
    .normalize("NFC")
    .split(/\s+/u)
    .filter((part) => part !== "")
    .join(" ")
    .toLowerCase()
    .replace(/[.!?]+$/u, "")
    .trimEnd();
}

export const isAccepted = (value: string, accepted: readonly string[]): boolean =>
  accepted.some((phrase) => typed(phrase) === typed(value));

/** One insertion, deletion, substitution or swap of neighbours. */
export function oneEditApart(a: string[], b: string[]): boolean {
  if (Math.abs(a.length - b.length) > 1) {
    return false;
  }
  let at = 0;
  while (at < a.length && at < b.length && a[at] === b[at]) {
    at += 1;
  }
  const same = (x: string[], y: string[]) => x.join("") === y.join("");
  if (at === a.length && at === b.length) {
    return false;
  }
  if (a.length > b.length) {
    return same(a.slice(at + 1), b.slice(at));
  }
  if (b.length > a.length) {
    return same(a.slice(at), b.slice(at + 1));
  }
  const swapped = a[at] === b[at + 1] && a[at + 1] === b[at];
  return (
    same(a.slice(at + 1), b.slice(at + 1)) || (swapped && same(a.slice(at + 2), b.slice(at + 2)))
  );
}

export function isClose(value: string, accepted: readonly string[]): boolean {
  const given = Array.from(typed(value));
  return accepted.some((phrase) => oneEditApart(given, Array.from(typed(phrase))));
}
