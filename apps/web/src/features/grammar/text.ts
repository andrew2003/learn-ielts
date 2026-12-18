import type { LocalizedText } from "../../api/grammar";
import type { ExplainLanguage } from "./explain-lang";

const OTHER: Record<ExplainLanguage, ExplainLanguage> = { vi: "en", en: "vi" };

/** The text in each wanted language; when none of them exists, the other language. */
export function localized(text: LocalizedText, languages: readonly ExplainLanguage[]): string[] {
  const wanted = languages.flatMap((language) => {
    const value = text[language];
    return value === null || value === "" ? [] : [value];
  });
  if (wanted.length > 0) {
    return wanted;
  }
  return languages.flatMap((language) => {
    const value = text[OTHER[language]];
    return value === null || value === "" ? [] : [value];
  });
}

export const titleOf = (text: LocalizedText, languages: readonly ExplainLanguage[]): string =>
  localized(text, languages)[0] ?? "";

export function formatDate(iso: string, language: string): string {
  return new Intl.DateTimeFormat(language, { dateStyle: "medium" }).format(new Date(iso));
}

/** The pieces of a text around a quote, so the quote can be marked. */
export function splitAtQuotes(
  text: string,
  quotes: readonly string[],
): { text: string; quoted: boolean }[] {
  const parts: { text: string; quoted: boolean }[] = [];
  let rest = text;
  for (;;) {
    let best: { at: number; quote: string } | null = null;
    for (const quote of quotes) {
      const at = quote === "" ? -1 : rest.indexOf(quote);
      if (at >= 0 && (best === null || at < best.at)) {
        best = { at, quote };
      }
    }
    if (best === null) {
      break;
    }
    if (best.at > 0) {
      parts.push({ text: rest.slice(0, best.at), quoted: false });
    }
    parts.push({ text: best.quote, quoted: true });
    rest = rest.slice(best.at + best.quote.length);
  }
  if (rest !== "") {
    parts.push({ text: rest, quoted: false });
  }
  return parts;
}
