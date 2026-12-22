import { Button, EmptyState } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { errorText } from "../../api/error-text";
import { useApi } from "../../api/context";
import type { GrammarSession } from "../../api/grammar";
import { uuidv7 } from "../../api/uuid";
import { useSettings } from "../../app/settings";
import { useCompleteDailyItem } from "../home/use-complete-item";
import { MasteryBadge } from "./labels";
import { grammarKeys, hasCode } from "./query";
import { formatDate } from "./text";
import type { SessionCache } from "./use-session-cache";

export function WrapUpStep({ session, cache }: { session: GrammarSession; cache: SessionCache }) {
  const { t } = useTranslation("grammar");
  const { t: apiText } = useTranslation("api");
  const { language } = useSettings();
  const api = useApi();
  const asked = useRef(false);
  const [problem, setProblem] = useState<string | null>(null);
  const today = useQuery({ queryKey: grammarKeys.today, queryFn: () => api.getGrammarToday() });
  const open = session.state !== "finished";
  const complete = useCompleteDailyItem();
  const saved = session.summary !== null;

  useEffect(() => {
    if (saved) {
      void complete({
        kind: session.mode === "review" ? "grammar_review" : "grammar_lesson",
        topicCode: session.topic_code,
      });
    }
  }, [complete, saved, session.mode, session.topic_code]);

  const finish = async () => {
    setProblem(null);
    try {
      cache.replace(
        await api.updateGrammarSession(session.session_id, { finished: true }, uuidv7()),
      );
    } catch (failure) {
      if (hasCode(failure, "SESSION_FINISHED")) {
        await cache.reload(session.session_id).catch(() => undefined);
      } else {
        setProblem(errorText(apiText, failure));
      }
    }
  };

  useEffect(() => {
    if (open && !asked.current) {
      asked.current = true;
      void finish();
    }
    // The session is closed once, when the step opens.
  }, []);

  const next = today.data?.items.find((item) => item.topic_code !== session.topic_code);
  const summary = session.summary;
  return (
    <div className="grammar-stack">
      {problem === null ? null : (
        <p className="grammar-error" role="alert">
          {problem}
        </p>
      )}
      {problem !== null ? (
        <Button
          onClick={() => {
            void finish();
          }}
        >
          {t("wrap.retry")}
        </Button>
      ) : null}
      {summary === null ? (
        problem === null ? (
          <p role="status">{t("wrap.saving")}</p>
        ) : null
      ) : (
        <div className="grammar-card" aria-live="polite">
          <p>{t("wrap.answered", { count: summary.answered })}</p>
          <p>{t("wrap.correct", { count: summary.correct })}</p>
          <p className="grammar-row">
            {t("wrap.mastery")} <MasteryBadge level={summary.mastery_before} />
            <span aria-hidden="true">→</span>
            <MasteryBadge level={summary.mastery_after} />
          </p>
          <p>
            {summary.next_review_at === null
              ? t("wrap.noReview")
              : t("wrap.nextReview", { date: formatDate(summary.next_review_at, language) })}
          </p>
        </div>
      )}
      <p className="grammar-muted">{t("mastery.usableNote")}</p>
      {summary === null && problem === null ? null : (
        <div className="grammar-row">
          <Link className="ui-button ui-button--secondary" to="/grammar/today">
            {t("wrap.back")}
          </Link>
          <Link
            className="ui-button ui-button--secondary"
            to={`/grammar/play/fix-error/${session.topic_code}`}
          >
            {t("game.fixError")}
          </Link>
          <Link
            className="ui-button ui-button--secondary"
            to={`/grammar/play/build-sentence/${session.topic_code}`}
          >
            {t("game.buildSentence")}
          </Link>
          {next === undefined ? null : (
            <Link
              className="ui-button ui-button--primary"
              to={`/grammar/${next.kind === "review" ? "review" : "lesson"}/${next.topic_code}`}
            >
              {t("wrap.next")}
            </Link>
          )}
        </div>
      )}
      {summary === null && problem !== null ? <EmptyState message={t("wrap.notSaved")} /> : null}
    </div>
  );
}
