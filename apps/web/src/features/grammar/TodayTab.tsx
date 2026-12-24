import { Badge, EmptyState, LoadingState } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import type { GrammarTodayItem } from "../../api/grammar";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { useExplainLanguages } from "./explain-lang";
import { MasteryBadge, reasonText } from "./labels";
import { OfflineTopics, unreachable } from "./OfflineGrammar";
import { STEPS, grammarKeys } from "./query";
import { titleOf } from "./text";

const pathOf = (item: GrammarTodayItem) =>
  `/grammar/${item.kind === "review" ? "review" : "lesson"}/${item.topic_code}`;

export function TodayTab() {
  const { t } = useTranslation("grammar");
  const api = useApi();
  const languages = useExplainLanguages();
  const query = useQuery({ queryKey: grammarKeys.today, queryFn: () => api.getGrammarToday() });
  const retry = () => void query.refetch();
  const online = useOnlineStatus();
  if (unreachable(query.data, query.error, online)) {
    return <OfflineTopics />;
  }
  if (query.data === undefined) {
    return query.isError ? (
      <QueryError error={query.error} onRetry={retry} />
    ) : (
      <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
    );
  }
  const { items, resume } = query.data;
  const resumeTitle =
    resume === null
      ? ""
      : (() => {
          const found = items.find((item) => item.topic_code === resume.topic_code);
          return found === undefined ? resume.topic_code : titleOf(found.title, languages);
        })();
  return (
    <div className="grammar-stack">
      {resume === null ? null : (
        <div className="grammar-card grammar-resume">
          <p>
            {t("today.resume", {
              title: resumeTitle,
              step: STEPS.indexOf(resume.step) + 1,
              total: STEPS.length,
            })}
          </p>
          <Link
            className="ui-button ui-button--primary"
            to={`/grammar/lesson/${resume.topic_code}`}
          >
            {t("today.continue")}
          </Link>
        </div>
      )}
      {items.length === 0 ? (
        <EmptyState
          message={t("today.empty")}
          action={
            <Link className="ui-button ui-button--primary" to="/grammar/topics">
              {t("today.toMap")}
            </Link>
          }
        />
      ) : (
        <ul className="grammar-list">
          {items.slice(0, 20).map((item) => (
            <li key={`${item.kind}-${item.topic_code}`} className="grammar-card">
              <h2>{titleOf(item.title, languages)}</h2>
              <div className="grammar-row">
                <Badge tone={item.kind === "repeated_error" ? "warning" : "primary"}>
                  {t(`today.kind.${item.kind}`)}
                </Badge>
                <MasteryBadge level={item.mastery} />
                <span className="grammar-muted">{t("today.minutes", { count: item.minutes })}</span>
              </div>
              <p>{reasonText(t, item.reason)}</p>
              <Link className="ui-button ui-button--secondary" to={pathOf(item)}>
                {t(`today.action.${item.kind}`)}
                <span className="ui-visually-hidden"> {titleOf(item.title, languages)}</span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
