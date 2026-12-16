import { Badge } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { ErrorPatternSummary } from "../../api/learning";
import { causeKey, reasonKeys, statusKey, typeKey } from "./pattern-text";

export function PatternName({ pattern }: { pattern: ErrorPatternSummary }) {
  const { t } = useTranslation("errors");
  return (
    <>{t("pattern.name", { type: t(typeKey(pattern.code)), cause: t(causeKey(pattern.cause)) })}</>
  );
}

export function StatusBadge({ status }: { status: string }) {
  const { t } = useTranslation("errors");
  const key = statusKey(status);
  return <Badge tone={status === "relapsed" ? "warning" : "neutral"}>{t(key)}</Badge>;
}

/** Why a pattern is on the list, in words; the priority number is never shown. */
export function Reasons({ reasons }: { reasons: readonly string[] }) {
  const { t } = useTranslation("errors");
  const keys = reasonKeys(reasons);
  if (keys.length === 0) {
    return null;
  }
  return (
    <ul className="error-reasons" aria-label={t("reasonsLabel")}>
      {keys.map((key) => (
        <li key={key}>{t(key)}</li>
      ))}
    </ul>
  );
}

export function RecentCount({ count }: { count: number }) {
  const { t } = useTranslation("errors");
  return <p className="error-count">{t("count7d", { count })}</p>;
}
