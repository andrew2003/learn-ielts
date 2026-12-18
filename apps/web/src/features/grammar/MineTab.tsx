import { EmptyState, LoadingState } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { QueryError } from "../../app/QueryError";
import { useExplainLanguages } from "./explain-lang";
import { grammarKeys } from "./query";
import { titleOf } from "./text";

/** Repeated errors the server proposes today; there is no other list of grammar errors yet. */
export function MineTab() {
  const { t } = useTranslation("grammar");
  const api = useApi();
  const languages = useExplainLanguages();
  const query = useQuery({ queryKey: grammarKeys.today, queryFn: () => api.getGrammarToday() });
  const retry = () => void query.refetch();
  if (query.data === undefined) {
    return query.isError ? (
      <QueryError error={query.error} onRetry={retry} />
    ) : (
      <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
    );
  }
  const repeated = query.data.items.filter((item) => item.kind === "repeated_error");
  return (
    <div className="grammar-stack">
      {repeated.length === 0 ? (
        <EmptyState message={t("mine.empty")} />
      ) : (
        <ul className="grammar-list">
          {repeated.map((item) => (
            <li key={item.topic_code} className="grammar-card">
              <h2>{item.reason.params.error_code ?? titleOf(item.title, languages)}</h2>
              <p>
                {t("mine.times", {
                  count: item.reason.params.count ?? 0,
                  days: item.reason.params.days ?? 0,
                })}
              </p>
              <Link
                className="ui-button ui-button--secondary"
                to={`/grammar/lesson/${item.topic_code}`}
              >
                {t("mine.study", { title: titleOf(item.title, languages) })}
              </Link>
            </li>
          ))}
        </ul>
      )}
      <Link className="ui-button ui-button--secondary" to="/error-book">
        {t("mine.errorBook")}
      </Link>
    </div>
  );
}
