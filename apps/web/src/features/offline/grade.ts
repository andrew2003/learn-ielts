/** The same rules as the server, so an answer graded without a network never changes later. */

const FORMS = new Map([
  ["isn't", "is not"],
  ["aren't", "are not"],
  ["wasn't", "was not"],
  ["weren't", "were not"],
  ["don't", "do not"],
  ["doesn't", "does not"],
  ["didn't", "did not"],
  ["haven't", "have not"],
  ["hasn't", "has not"],
  ["hadn't", "had not"],
  ["won't", "will not"],
  ["wouldn't", "would not"],
  ["shouldn't", "should not"],
  ["couldn't", "could not"],
  ["mustn't", "must not"],
  ["needn't", "need not"],
  ["shan't", "shall not"],
  ["can't", "cannot"],
  ["let's", "let us"],
  ["i'm", "i am"],
]);

const IS_BASES = ["it", "he", "she", "that", "there", "here", "what", "who", "where", "how"];
const SUFFIXES = [
  ["'re", "are"],
  ["'ve", "have"],
  ["'ll", "will"],
  ["'m", "am"],
] as const;

const SPACES = /\p{White_Space}+/u;
const EDGES = /^\p{White_Space}+|\p{White_Space}+$/gu;
const MARKS_ONLY = /^[,;:.!?]+$/u;
const TAIL = /[,;:.!?]*$/u;
const AFTER_CAN = /^not([,;:.!?]*)$/u;
const DOTTED = /^\p{Alphabetic}(?:\.\p{Alphabetic})+\.?$/u;

const trim = (text: string): string => text.replace(EDGES, "");
const words = (text: string): string[] => text.split(SPACES).filter((part) => part !== "");

function normalise(text: string): string {
  const lowered = words(text.normalize("NFC").replace(/[’‘]/gu, "'")).join(" ").toLowerCase();
  return /[.!?]$/u.test(lowered) ? trim(lowered.slice(0, -1)) : lowered;
}

function expandWord(word: string): string {
  const long = FORMS.get(word);
  if (long !== undefined) {
    return long;
  }
  const base = word.slice(0, -2);
  if (word.endsWith("'s") && IS_BASES.includes(base)) {
    return `${base} is`;
  }
  for (const [suffix, full] of SUFFIXES) {
    if (word.endsWith(suffix) && word.length > suffix.length) {
      return `${word.slice(0, -suffix.length)} ${full}`;
    }
  }
  return word;
}

function expandToken(token: string): string {
  const tail = TAIL.exec(token)?.[0] ?? "";
  const core = token.slice(0, token.length - tail.length);
  if (DOTTED.test(core)) {
    return `${core.replaceAll(".", "")}${tail.startsWith(".") ? tail.slice(1) : tail}`;
  }
  return `${expandWord(core)}${tail}`;
}

function canonical(text: string): string {
  const out: string[] = [];
  for (const word of words(normalise(text)).flatMap((token) => words(expandToken(token)))) {
    const last = out.at(-1);
    const rest = AFTER_CAN.exec(word)?.[1];
    if (last !== undefined && MARKS_ONLY.test(word)) {
      out[out.length - 1] = `${last}${word}`;
    } else if (last === "can" && rest !== undefined) {
      out[out.length - 1] = `cannot${rest}`;
    } else {
      out.push(word);
    }
  }
  return out.join(" ");
}

export function matches(given: string, accepted: readonly string[]): boolean {
  const wanted = canonical(given);
  return wanted !== "" && accepted.some((answer) => canonical(answer) === wanted);
}

export function isCorrect(
  value: string | readonly string[],
  pieces: readonly string[],
  accepted: readonly string[],
): boolean {
  if (typeof value === "string") {
    return matches(value, accepted);
  }
  // Every piece, each exactly once.
  const sorted = (list: readonly string[]) => list.map(trim).sort();
  const given = sorted(value);
  const offered = sorted(pieces);
  return (
    given.length === offered.length &&
    given.every((piece, index) => piece === offered[index]) &&
    matches(value.map(trim).join(" "), accepted)
  );
}
