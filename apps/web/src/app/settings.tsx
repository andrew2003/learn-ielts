import { createContext, useContext, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";

import { i18n } from "../i18n/setup";
import type { Language } from "../i18n/setup";

export type FontScale = 90 | 100 | 115 | 130;
export type Theme = "light" | "dark" | "system";
export const FONT_SCALES: readonly FontScale[] = [90, 100, 115, 130];
export const THEMES: readonly Theme[] = ["light", "dark", "system"];

export interface Settings {
  language: Language;
  setLanguage: (language: Language) => void;
  fontScale: FontScale;
  setFontScale: (scale: FontScale) => void;
  theme: Theme;
  setTheme: (theme: Theme) => void;
}

const SettingsContext = createContext<Settings | null>(null);

export interface SettingsProviderProps {
  initialLanguage: Language;
  initialFontScale?: FontScale;
  initialTheme?: Theme;
  children: ReactNode;
}

export function SettingsProvider({
  initialLanguage,
  initialFontScale = 100,
  initialTheme = "system",
  children,
}: SettingsProviderProps) {
  const [language, setLanguage] = useState<Language>(initialLanguage);
  const [fontScale, setFontScale] = useState<FontScale>(initialFontScale);
  const [theme, setTheme] = useState<Theme>(initialTheme);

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
    () => ({ language, setLanguage, fontScale, setFontScale, theme, setTheme }),
    [language, fontScale, theme],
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
