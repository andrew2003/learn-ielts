import { EmptyState, LoadingState } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import type { VocabProgress } from "../../api/vocabulary";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { TOPICS } from "../listening/practice/filters";
import { STATS_KEY } from "./query";

const STATES = ["new", "learning", "review", "known", "suspended"] as const;

function Stats({ data }: { data: VocabProgress }) {
  const { t } = useTranslation("vocab");
  const { t: listening } = useTranslation("listening");
  const { language } = useSettings();
  const percent = new Intl.NumberFormat(language, { style: "percent", maximumFractionDigits: 0 });
  const day = new Intl.DateTimeFormat(language, {
    day: "numeric",
    month: "short",
    timeZone: "UTC",
  });
  const rate = (value: number | null) =>
    value === null ? t("stats.tooFew") : percent.format(value);
  const topic = (value: string) =>
    TOPICS.some((known) => known === value) ? listening(`practice.topic.${value}`) : value;
  const most = Math.max(1, ...data.forecast.map((entry) => entry.due_count));
  return (
    <div className="vocab-stack">
      <h2>{t("stats.words")}</h2>
      <ul className="vocab-list">
        {STATES.map((state) => (
          <li key={state}>{t(`stats.state.${state}`, { count: data.states[state] })}</li>
        ))}
      </ul>
      <h2>{t("stats.retention")}</h2>
      <p>
        {t("stats.retentionValue", {
          rate: rate(data.retention_30d.rate),
          count: data.retention_30d.reviews,
        })}
      </p>
      <h2>{t("stats.memories")}</h2>
      <ul className="vocab-list">
        {data.by_memory.map((entry) => (
          <li key={entry.memory}>
            <strong>{t(`card.memory.${entry.memory}`)}</strong>:{" "}
            {t("stats.memory", {
              due: entry.due_count,
              reviews: entry.reviews_30d,
              rate: rate(entry.rate),
            })}
          </li>
        ))}
      </ul>
      <p>{t("stats.readNotHeard", { count: data.read_not_heard_count })}</p>
      <h2>{t("stats.weak")}</h2>
      {data.weak_topics.length === 0 ? (
        <p>{t("stats.noWeak")}</p>
      ) : (
        <ul className="vocab-list">
          {data.weak_topics.map((entry) => (
            <li key={entry.topic}>
              {t("stats.topic", {
                topic: topic(entry.topic),
                rate: rate(entry.rate),
                count: entry.reviews,
              })}
            </li>
          ))}
        </ul>
      )}
      <h2 id="stats-forecast">{t("stats.forecast")}</h2>
      <ul className="vocab-forecast" aria-labelledby="stats-forecast">
        {data.forecast.map((entry) => (
          <li key={entry.date}>
            <span>{day.format(new Date(entry.date))}</span>
            <span>{entry.due_count}</span>
            <span className="vocab-forecast__track" aria-hidden="true">
              <span style={{ width: `${String((entry.due_count / most) * 100)}%` }} />
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function StatsTab() {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const query = useQuery({
    queryKey: STATS_KEY,
    queryFn: () => api.getVocabProgress(),
    gcTime: 0,
  });
  const retry = () => void query.refetch();
  if (query.data === undefined) {
    return query.isError ? (
      <QueryError error={query.error} onRetry={retry} />
    ) : (
      <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
    );
  }
  if (STATES.every((state) => query.data.states[state] === 0)) {
    return (
      <EmptyState
        message={t("stats.empty")}
        action={
          <Link className="vocab-tap" to="/vocabulary/words">
            {t("decks.addWords")}
          </Link>
        }
      />
    );
  }
  return <Stats data={query.data} />;
}
