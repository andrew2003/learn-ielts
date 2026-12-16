import { Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

export function ExamLocked() {
  const { t } = useTranslation("vocab");
  return (
    <Notice kind="info">
      <p role="status">{t("lock.title")}</p>
      <p>{t("lock.message")}</p>
    </Notice>
  );
}
