import type { CardField, LocalizedText } from "../../api/vocabulary";
import type { Language } from "../../i18n/setup";

export interface ShownMeaning {
  text: string;
  field: CardField;
}

/** The meaning in the app language, else in the other one. */
export function meaningOf(meaning: LocalizedText, language: Language): ShownMeaning | null {
  const order: Language[] = language === "vi" ? ["vi", "en"] : ["en", "vi"];
  for (const code of order) {
    const text = meaning[code];
    if (text !== null && text !== "") {
      return { text, field: `meaning_${code}` };
    }
  }
  return null;
}

const POS = [
  "noun",
  "verb",
  "adjective",
  "adverb",
  "preposition",
  "conjunction",
  "pronoun",
  "determiner",
  "interjection",
  "phrase",
  "other",
] as const;

export const PARTS_OF_SPEECH = POS;

export const posKey = (pos: string): `pos.${(typeof POS)[number]}` =>
  `pos.${POS.find((known) => known === pos) ?? "other"}`;

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** "in 3 days": minutes under an hour, hours under a day, else days. */
export function dueText(due: string, now: number, language: Language): string {
  const left = Math.max(Date.parse(due) - now, 0);
  const format = new Intl.RelativeTimeFormat(language, { numeric: "always" });
  if (left < HOUR) {
    return format.format(Math.max(Math.round(left / MINUTE), 1), "minute");
  }
  if (left < DAY) {
    return format.format(Math.round(left / HOUR), "hour");
  }
  return format.format(Math.round(left / DAY), "day");
}

export const dateText = (iso: string, language: Language): string =>
  new Intl.DateTimeFormat(language).format(new Date(iso));
