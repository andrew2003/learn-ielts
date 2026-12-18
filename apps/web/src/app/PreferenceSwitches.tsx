import { SegmentedControl } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { useMatches } from "react-router";

import { useCachedMe, useSaveSettings } from "../features/settings/queries";
import { LANGUAGES, LANGUAGE_CODES } from "../i18n/setup";
import { THEMES, useSettings } from "./settings";
import type { Theme } from "./settings";

const THEME_ICONS = { light: "sun", dark: "moon", system: "monitor" } as const;
const THEME_KEYS = {
  light: "preferences.themeLight",
  dark: "preferences.themeDark",
  system: "preferences.themeSystem",
} as const satisfies Record<Theme, string>;
const LANGUAGE_KEYS = { vi: "preferences.languageVi", en: "preferences.languageEn" } as const;

/** A route marks itself with `handle: { hidePreferenceSwitches: true }` (the exam room does). */
export function useSwitchesHidden(): boolean {
  return useMatches().some(
    (match) =>
      typeof match.handle === "object" &&
      match.handle !== null &&
      (match.handle as { hidePreferenceSwitches?: unknown }).hidePreferenceSwitches === true,
  );
}

export function PreferenceSwitches() {
  const { t } = useTranslation("app");
  const { language, setLanguage, theme, setTheme } = useSettings();
  const signedIn = useCachedMe() !== null;
  const save = useSaveSettings();
  if (useSwitchesHidden()) {
    return null;
  }
  return (
    <div className="preference-switches">
      <SegmentedControl
        name="preference-language"
        label={t("preferences.language")}
        value={language}
        onChange={(next) => {
          setLanguage(next);
        }}
        options={LANGUAGES.map((code) => ({
          value: code,
          label: LANGUAGE_CODES[code],
          accessibleName: t(LANGUAGE_KEYS[code]),
        }))}
      />
      <SegmentedControl
        name="preference-theme"
        label={t("preferences.theme")}
        value={theme}
        onChange={(next) => {
          if (signedIn) {
            void save({ theme: next }, { rollback: false });
          } else {
            setTheme(next);
          }
        }}
        options={THEMES.map((code) => ({
          value: code,
          label: t(THEME_KEYS[code]),
          icon: THEME_ICONS[code],
          hideLabel: true,
        }))}
      />
    </div>
  );
}
