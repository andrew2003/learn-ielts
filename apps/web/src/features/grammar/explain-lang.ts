import { useSettings } from "../../app/settings";

export type ExplainLanguage = "vi" | "en";

/** The languages the explanations are shown in. Today it is the app language. */
export function useExplainLanguages(): ExplainLanguage[] {
  const { language } = useSettings();
  return [language];
}
