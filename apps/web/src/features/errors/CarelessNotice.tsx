import { Button, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import type { ErrorPatternSummary } from "../../api/learning";
import { detailPath } from "./paths";

export interface CarelessNoticeProps {
  pattern: ErrorPatternSummary;
  onKeep: () => void;
}

/** A Careless pattern that came back: ask the learner again, never block. */
export function CarelessNotice({ pattern, onKeep }: CarelessNoticeProps) {
  const { t } = useTranslation("errors");
  const navigate = useNavigate();
  return (
    <Notice kind="warning">
      <p>{t("careless.message", { count: pattern.count_7d })}</p>
      <div className="error-actions">
        <Button
          variant="secondary"
          onClick={() => {
            void navigate(detailPath(pattern.id));
          }}
        >
          {t("careless.look")}
        </Button>
        <Button variant="secondary" onClick={onKeep}>
          {t("careless.keep")}
        </Button>
      </div>
    </Notice>
  );
}
