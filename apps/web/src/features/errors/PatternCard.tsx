import { Badge, Button, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import type { ErrorPatternSummary } from "../../api/learning";
import { CarelessNotice } from "./CarelessNotice";
import { fixTarget } from "./fix-target";
import { shouldAskAboutCareless } from "./pattern-text";
import { PatternExample } from "./PatternExample";
import { PatternName, Reasons, RecentCount, StatusBadge } from "./PatternParts";
import type { ErrorBookPrefs } from "./prefs";
import { SuggestFixedStrip } from "./SuggestFixedStrip";
import { usePatternExample } from "./use-pattern-example";
import type { StatusProblem } from "./use-status-change";

export interface PatternCardProps {
  pattern: ErrorPatternSummary;
  prefs: ErrorBookPrefs;
  offline: boolean;
  busy: boolean;
  problem: StatusProblem | null;
  onLater: () => void;
  onKeepCareless: () => void;
  onMarkFixed: () => void;
  onNotYet: () => void;
}

export function PatternCard(props: PatternCardProps) {
  const { pattern, prefs } = props;
  const { t } = useTranslation("errors");
  const navigate = useNavigate();
  const example = usePatternExample(pattern.id);
  const target = fixTarget(pattern.cause, example.data?.section_id);
  const askCareless = shouldAskAboutCareless(pattern, prefs.careless[pattern.id]);
  const showStrip = pattern.suggest_fixed && prefs.notYet[pattern.id] !== pattern.last_seen_at;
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
      <PatternExample example={example} />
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
        {target.kind === "note" ? (
          <p>{t("fix.note")}</p>
        ) : (
          <>
            <Button
              disabled={example.isPending}
              onClick={() => {
                void navigate(target.path);
              }}
            >
              {t("fix.now")}
            </Button>
            {target.kind === "soon" ? <Badge>{t("fix.soon")}</Badge> : null}
          </>
        )}
        <Button variant="secondary" onClick={props.onLater}>
          {t("fix.later")}
        </Button>
      </div>
    </li>
  );
}
