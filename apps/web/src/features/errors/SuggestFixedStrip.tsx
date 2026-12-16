import { Button, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

export interface SuggestFixedStripProps {
  busy: boolean;
  offline: boolean;
  onMark: () => void;
  onNotYet: () => void;
}

/** A soft hint only: nothing becomes fixed unless the learner clicks. */
export function SuggestFixedStrip({ busy, offline, onMark, onNotYet }: SuggestFixedStripProps) {
  const { t } = useTranslation("errors");
  return (
    <Notice kind="success">
      <p>{t("suggest.message")}</p>
      <div className="error-actions">
        <Button loading={busy} disabled={offline} onClick={onMark}>
          {t("suggest.mark")}
        </Button>
        <Button variant="secondary" onClick={onNotYet}>
          {t("suggest.notYet")}
        </Button>
      </div>
    </Notice>
  );
}
