import { Button, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type { ErrorPatternSummary } from "../../api/learning";
import { CarelessNotice } from "./CarelessNotice";
import { shouldAskAboutCareless } from "./pattern-text";
import { PatternName, Reasons, RecentCount, StatusBadge } from "./PatternParts";
import type { ErrorBookPrefs } from "./prefs";
import { SuggestFixedStrip } from "./SuggestFixedStrip";
import { detailPath } from "./paths";
import type { StatusProblem } from "./use-status-change";

export interface PatternRowProps {
  pattern: ErrorPatternSummary;
  prefs: ErrorBookPrefs;
  mode: "all" | "fixed";
  offline: boolean;
  busy: boolean;
  problem: StatusProblem | null;
  onKeepCareless: () => void;
  onMarkFixed: () => void;
  onNotYet: () => void;
  onReopen: () => void;
}

export function PatternRow(props: PatternRowProps) {
  const { pattern, prefs } = props;
  const { t } = useTranslation("errors");
  const askCareless =
    props.mode === "all" && shouldAskAboutCareless(pattern, prefs.careless[pattern.id]);
  const showStrip =
    props.mode === "all" &&
    pattern.suggest_fixed &&
    prefs.notYet[pattern.id] !== pattern.last_seen_at;
  return (
    <li className="error-card">
      <h3 className="error-card__title">
        <PatternName pattern={pattern} />
      </h3>
      <p>
        <StatusBadge status={pattern.status} />
      </p>
      <RecentCount count={pattern.count_7d} />
      <Reasons reasons={pattern.reasons} />
      {askCareless ? <CarelessNotice pattern={pattern} onKeep={props.onKeepCareless} /> : null}
      {showStrip ? (
        <SuggestFixedStrip
          busy={props.busy}
          offline={props.offline}
          onMark={props.onMarkFixed}
          onNotYet={props.onNotYet}
        />
      ) : null}
      {props.problem === null ? null : (
        <Notice kind={props.problem === "changed" ? "warning" : "error"}>
          <span role="alert">{t(`problem.${props.problem}`)}</span>
        </Notice>
      )}
      <div className="error-actions">
        {props.mode === "fixed" ? (
          <Button
            variant="secondary"
            loading={props.busy}
            disabled={props.offline}
            onClick={props.onReopen}
          >
            {t("reopen")}
          </Button>
        ) : null}
        <Link to={detailPath(pattern.id)}>{t("details")}</Link>
      </div>
    </li>
  );
}
