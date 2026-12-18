import { EmptyState, LoadingState, TextField, Badge } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router";

import { useApi } from "../../api/context";
import { QueryError } from "../../app/QueryError";
import { useExplainLanguages } from "./explain-lang";
import { grammarKeys } from "./query";
import { titleOf } from "./text";

const DEBOUNCE_MS = 300;
const MAX = 60;

export function LookupTab() {
  const { t } = useTranslation("grammar");
  const api = useApi();
  const languages = useExplainLanguages();
  const [params, setParams] = useSearchParams();
  const [typed, setTyped] = useState(params.get("q") ?? "");
  const [sent, setSent] = useState((params.get("q") ?? "").trim());

  useEffect(() => {
    const timer = setTimeout(() => {
      const clean = typed.trim().slice(0, MAX);
      setSent(clean);
      setParams(clean === "" ? {} : { q: clean }, { replace: true });
    }, DEBOUNCE_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [typed, setParams]);

  const query = useQuery({
    queryKey: grammarKeys.search(sent),
    queryFn: () => api.searchGrammar(sent),
    enabled: sent !== "",
  });
  const retry = () => void query.refetch();

  let results;
  if (sent === "") {
    results = <p className="grammar-muted">{t("lookup.hint")}</p>;
  } else if (query.data === undefined) {
    results = query.isError ? (
      <QueryError error={query.error} onRetry={retry} />
    ) : (
      <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
    );
  } else if (query.data.items.length === 0) {
    results = <EmptyState message={t("lookup.empty")} />;
  } else {
    results = (
      <ul className="grammar-list">
        {query.data.items.slice(0, 20).map((item) => {
          const title = titleOf(item.title, languages);
          return (
            <li key={item.topic_code} className="grammar-card">
              <h2>
                {item.available ? (
                  <Link to={`/grammar/lesson/${item.topic_code}`}>{title}</Link>
                ) : (
                  <span aria-disabled="true">{title}</span>
                )}
              </h2>
              <div className="grammar-row">
                <Badge>{item.topic_code}</Badge>
                <span className="grammar-muted">{t("lookup.level", { level: item.level })}</span>
                <Badge tone="primary">
                  {item.matched === "error_code"
                    ? t("lookup.errorCode", { code: sent.toUpperCase() })
                    : t("lookup.keyword")}
                </Badge>
                {item.available ? null : <Badge>{t("topics.preparing")}</Badge>}
              </div>
            </li>
          );
        })}
      </ul>
    );
  }
  return (
    <div className="grammar-stack">
      <TextField
        type="search"
        label={t("lookup.label")}
        hint={t("lookup.help")}
        value={typed}
        maxLength={MAX}
        autoComplete="off"
        spellCheck={false}
        onChange={(event) => {
          setTyped(event.target.value);
        }}
      />
      <div aria-live="polite">{results}</div>
    </div>
  );
}
