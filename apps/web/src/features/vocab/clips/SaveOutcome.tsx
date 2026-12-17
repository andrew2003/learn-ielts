import { Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { SaveState } from "./use-save-sentence";

export function SaveOutcome({ state }: { state: SaveState }) {
  const { t } = useTranslation("vocab");
  if (state === null) {
    return null;
  }
  return state === "saved" ? (
    <p role="status">{t("heard.saved")}</p>
  ) : (
    <Notice kind="error">
      <span role="alert">{t(`heard.${state}`)}</span>
    </Notice>
  );
}
