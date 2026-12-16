const PAGE = "https://dictionary.cambridge.org/dictionary/english/";
const SITE = "https://dictionary.cambridge.org/";
const PLAIN = /^[a-z0-9\-._~]$/;

/** The page of a word; the app only links to it and never reads it. */
export function cambridgeUrl(headword: string): string {
  let url = PAGE;
  for (const byte of new TextEncoder().encode(headword.toLowerCase())) {
    const char = String.fromCharCode(byte);
    if (char === " ") {
      url += "-";
    } else if (PLAIN.test(char)) {
      url += char;
    } else {
      url += `%${byte.toString(16).toUpperCase().padStart(2, "0")}`;
    }
  }
  return url;
}

export const isCambridgeUrl = (url: string): boolean => url.startsWith(SITE);

/** Credit for the open dictionaries, as their licences ask. */
export const DICTIONARY_SOURCES = [
  {
    source: "English Wiktionary (kaikki.org)",
    licence: "CC BY-SA 4.0",
    url: "https://en.wiktionary.org/wiki/Wiktionary:Copyrights",
  },
  {
    source: "Vietnamese Wiktionary (kaikki.org)",
    licence: "CC BY-SA 4.0",
    url: "https://creativecommons.org/licenses/by-sa/4.0/",
  },
  {
    source: "CMU Pronouncing Dictionary",
    licence: "BSD-2-Clause",
    url: "https://github.com/cmusphinx/cmudict/blob/master/LICENSE",
  },
  {
    source: "CEFR-J Wordlist 1.5, Tono Laboratory (TUFS)",
    licence: "Free with citation",
    url: "https://github.com/openlanguageprofiles/olp-en-cefrj",
  },
  {
    source: "Octanove Vocabulary Profile C1/C2",
    licence: "CC BY-SA 4.0",
    url: "https://github.com/openlanguageprofiles/olp-en-cefrj",
  },
] as const;
