import { useSettings } from "../../app/settings";
import { useAccountSettings } from "../settings/queries";

export type ExplainLanguage = "vi" | "en";

/** The languages the explanations are shown in: the account's choice, or the app language while it is unknown. */
export function useExplainLanguages(): ExplainLanguage[] {
  const { language } = useSettings();
  const setting = useAccountSettings().data?.data.explain_lang;
  if (setting === "both") {
    return ["vi", "en"];
  }
  return [setting ?? language];
}
