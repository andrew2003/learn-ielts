import i18next from "i18next";
import { initReactI18next } from "react-i18next";

import { deviceStorage, initialLanguage } from "../app/preferences";

export type Language = "vi" | "en";
export const LANGUAGES: readonly Language[] = ["vi", "en"];
/** Language codes shown on the switch; they are codes, not translatable text. */
export const LANGUAGE_CODES: Record<Language, string> = { vi: "VI", en: "EN" };

type Dictionary = Record<string, unknown>;

const modules = import.meta.glob<Dictionary>("../**/locales/*.json", {
  eager: true,
  import: "default",
});

export interface LocaleFile {
  path: string;
  namespace: string;
  language: Language;
  content: Dictionary;
}

function parsePath(path: string): { namespace: string; language: Language } | null {
  const match = /\/([^/]+)\/locales\/(vi|en)\.json$/.exec(path);
  if (match === null) {
    return null;
  }
  return { namespace: match[1] ?? "", language: match[2] as Language };
}

export const LOCALE_FILES: LocaleFile[] = Object.entries(modules).flatMap(([path, content]) => {
  const parsed = parsePath(path);
  return parsed === null ? [] : [{ path, content, ...parsed }];
});

let strictMissingKeys = false;

/** Tests turn this on so a screen that uses a missing key fails. */
export function setStrictMissingKeys(strict: boolean): void {
  strictMissingKeys = strict;
}

const resources: Record<string, Record<string, Dictionary>> = { vi: {}, en: {} };
for (const file of LOCALE_FILES) {
  const bucket = resources[file.language];
  if (bucket !== undefined) {
    bucket[file.namespace] = file.content;
  }
}

export const i18n = i18next.createInstance();

void i18n.use(initReactI18next).init({
  resources,
  lng: initialLanguage(
    deviceStorage(),
    typeof navigator === "undefined" ? undefined : navigator.language,
  ),
  fallbackLng: false,
  ns: Object.keys(resources["en"] ?? {}),
  defaultNS: "app",
  interpolation: { escapeValue: false },
  saveMissing: true,
  missingKeyHandler: (_languages, namespace, key) => {
    if (strictMissingKeys) {
      throw new Error(`Missing translation: ${namespace}:${key}`);
    }
  },
  returnNull: false,
  initAsync: false,
});
