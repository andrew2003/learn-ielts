import type { Language } from "../i18n/setup";

export type ThemeChoice = "light" | "dark" | "system";

export const PREFERENCES_KEY = "learn-ielts.prefs.v1";

export interface Preferences {
  language?: Language;
  theme?: ThemeChoice;
  /** Single-key shortcuts of the audio bar; on unless the learner turned them off. */
  shortcuts?: boolean;
}

type PreferenceStorage = Pick<Storage, "getItem" | "setItem">;

const isLanguage = (value: unknown): value is Language => value === "vi" || value === "en";
const isTheme = (value: unknown): value is ThemeChoice =>
  value === "light" || value === "dark" || value === "system";

export function readPreferences(storage: PreferenceStorage | null): Preferences {
  try {
    const text = storage?.getItem(PREFERENCES_KEY);
    if (text === null || text === undefined) {
      return {};
    }
    const parsed: unknown = JSON.parse(text);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
      return {};
    }
    const record = parsed as Record<string, unknown>;
    const out: Preferences = {};
    if (isLanguage(record["language"])) {
      out.language = record["language"];
    }
    if (isTheme(record["theme"])) {
      out.theme = record["theme"];
    }
    if (typeof record["shortcuts"] === "boolean") {
      out.shortcuts = record["shortcuts"];
    }
    return out;
  } catch {
    return {};
  }
}

export function writePreferences(storage: PreferenceStorage | null, patch: Preferences): void {
  try {
    storage?.setItem(PREFERENCES_KEY, JSON.stringify({ ...readPreferences(storage), ...patch }));
  } catch {
    // The choice then lasts for this page load only.
  }
}

export function deviceStorage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export function initialLanguage(
  storage: PreferenceStorage | null,
  navigatorLanguage: string | undefined,
): Language {
  const stored = readPreferences(storage).language;
  if (stored !== undefined) {
    return stored;
  }
  return navigatorLanguage?.toLowerCase().startsWith("en") === true ? "en" : "vi";
}

export function initialTheme(storage: PreferenceStorage | null): ThemeChoice {
  return readPreferences(storage).theme ?? "system";
}

export function shortcutsEnabled(storage: PreferenceStorage | null): boolean {
  return readPreferences(storage).shortcuts ?? true;
}
