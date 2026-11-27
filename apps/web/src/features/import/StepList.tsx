import { Badge, Button, Icon } from "@learn-ielts/ui";
import type { IconName } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { ImportState } from "../../api/content";
import { codeText } from "../../api/error-text";

type Step = ImportState["steps"][number];

const STEP_NAMES = [
  "checked",
  "paged",
  "tests_detected",
  "tests_selected",
  "recognized",
  "transcribed",
  "aligned",
  "preview",
];
const STATUSES: Record<string, IconName> = {
  pending: "info",
  running: "refresh",
  done: "success",
  failed: "error",
  skipped: "info",
};

export interface StepListProps {
  steps: readonly Step[];
  onRetry: (step: string) => void;
  retrying: string | null;
}

export function StepList({ steps, onRetry, retrying }: StepListProps) {
  const { t } = useTranslation("import");
  return (
    <ol className="import-steps" aria-label={t("detail.stepsLabel")}>
      {steps.map((step) => {
        const status = step.status in STATUSES ? step.status : "other";
        const name = STEP_NAMES.includes(step.name) ? step.name : "other";
        const failedParts = step.parts?.filter((part) => part.status === "failed") ?? [];
        return (
          <li key={step.name} className="import-step" data-status={status}>
            <p className="import-row__name">
              <Icon name={STATUSES[step.status] ?? "info"} /> {t(`detail.stepName.${name}`)}{" "}
              <Badge tone={step.status === "failed" ? "warning" : "neutral"}>
                {t(`detail.status.${status}`)}
              </Badge>
              {step.warnings !== undefined && step.warnings > 0 ? (
                <> · {t("detail.warnings", { count: step.warnings })}</>
              ) : null}
            </p>
            {step.status === "failed" && step.code !== undefined ? (
              <p className="import-row__error">{codeText(t, step.code)}</p>
            ) : null}
            {step.parts === undefined || step.parts.length === 0 ? null : (
              <ul className="import-parts" aria-label={t("detail.partsLabel")}>
                {step.parts.map((part) => (
                  <li key={part.part}>
                    {t("detail.part", { n: part.part })}:{" "}
                    {part.status === "done"
                      ? t("detail.partDone")
                      : t("detail.partFailed", {
                          reason: codeText(t, part.code ?? "UNKNOWN"),
                        })}
                  </li>
                ))}
              </ul>
            )}
            {failedParts.length > 0 ? <p>{t("detail.otherPartsKept")}</p> : null}
            {step.status === "failed" && step.retryable === true ? (
              <Button
                variant="secondary"
                loading={retrying === step.name}
                aria-label={t("detail.retryStep", {
                  step: t(`detail.stepName.${name}`),
                })}
                onClick={() => {
                  onRetry(step.name);
                }}
              >
                {t("list.retry")}
              </Button>
            ) : null}
          </li>
        );
      })}
    </ol>
  );
}
