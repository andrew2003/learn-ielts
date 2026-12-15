import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";

import { i18n } from "../i18n/setup";
import type { Language } from "../i18n/setup";
import {
  deviceStorage,
  initialLanguage,
  initialTheme,
  shortcutsEnabled,
  writePreferences,
} from "./preferences";

export type FontScale = 90 | 100 | 115 | 130;
export type Theme = "light" | "dark" | "system";
export const FONT_SCALES: readonly FontScale[] = [90, 100, 115, 130];
export const THEMES: readonly Theme[] = ["light", "dark", "system"];

export interface SetOptions {
  /** Save on this device. Default true; the preview page passes false. */
  remember?: boolean;
  /** False when the value comes from the account and not from the user. */
  chosen?: boolean;
}

export interface Settings {
  language: Language;
  setLanguage: (language: Language, options?: SetOptions) => void;
  /** Counts the language choices the user made in this page load; 0 means none yet. */
  languageChoices: number;
  fontScale: FontScale;
  setFontScale: (scale: FontScale) => void;
  theme: Theme;
  setTheme: (theme: Theme, options?: SetOptions) => void;
  shortcuts: boolean;
  setShortcuts: (on: boolean) => void;
}

const SettingsContext = createContext<Settings | null>(null);

export interface SettingsProviderProps {
  initialLanguage?: Language;
  initialFontScale?: FontScale;
  initialTheme?: Theme;
  children: ReactNode;
}

export function SettingsProvider({
  initialLanguage: languageProp,
  initialFontScale = 100,
  initialTheme: themeProp,
  children,
}: SettingsProviderProps) {
  const [language, setLanguageState] = useState<Language>(() => {
    const start =
      languageProp ??
      initialLanguage(
        deviceStorage(),
        typeof navigator === "undefined" ? undefined : navigator.language,
      );
    void i18n.changeLanguage(start);
    return start;
  });
  const [fontScale, setFontScale] = useState<FontScale>(initialFontScale);
  const [theme, setThemeState] = useState<Theme>(() => themeProp ?? initialTheme(deviceStorage()));
  const [languageChoices, setLanguageChoices] = useState(0);
  const [shortcuts, setShortcutsState] = useState(() => shortcutsEnabled(deviceStorage()));
  const setShortcuts = useCallback((on: boolean) => {
    setShortcutsState(on);
    writePreferences(deviceStorage(), { shortcuts: on });
  }, []);

  const setLanguage = useCallback((next: Language, options: SetOptions = {}) => {
    setLanguageState(next);
    if (options.remember ?? true) {
      writePreferences(deviceStorage(), { language: next });
    }
    if ((options.chosen ?? true) && (options.remember ?? true)) {
      setLanguageChoices((count) => count + 1);
    }
  }, []);
  const setTheme = useCallback((next: Theme, options: SetOptions = {}) => {
    setThemeState(next);
    if (options.remember ?? true) {
      writePreferences(deviceStorage(), { theme: next });
    }
  }, []);

  useEffect(() => {
    void i18n.changeLanguage(language);
    document.documentElement.lang = language;
  }, [language]);

  useEffect(() => {
    document.documentElement.dataset["fontScale"] = String(fontScale);
  }, [fontScale]);

  useEffect(() => {
    if (theme === "system") {
      delete document.documentElement.dataset["theme"];
    } else {
      document.documentElement.dataset["theme"] = theme;
    }
  }, [theme]);

  const value = useMemo(
    () => ({
      language,
      setLanguage,
      languageChoices,
      fontScale,
      setFontScale,
      theme,
      setTheme,
      shortcuts,
      setShortcuts,
    }),
    [language, setLanguage, languageChoices, fontScale, theme, setTheme, shortcuts, setShortcuts],
  );
  return <SettingsContext value={value}>{children}</SettingsContext>;
}

export function useSettings(): Settings {
  const value = useContext(SettingsContext);
  if (value === null) {
    throw new Error("useSettings needs a SettingsProvider above it.");
  }
  return value;
}
