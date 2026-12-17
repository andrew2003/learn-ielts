import { Badge, Button, LoadingState } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type { CollocationSuggestions } from "../../api/collocations";
import { QueryError } from "../../app/QueryError";
import { Marked } from "./Marked";
import { suggestionKey } from "./use-suggestions";
import type { useSuggestions } from "./use-suggestions";

interface LessonSuggestionsProps {
  state: ReturnType<typeof useSuggestions>;
  /** Null while nothing has been read yet. */
  data: CollocationSuggestions | null;
}

export function LessonSuggestions({ state, data }: LessonSuggestionsProps) {
  const { t } = useTranslation("collocations");
  const { query, gaveUp, save, saved, saving, failed } = state;
  const retry = () => void query.refetch();
  // The card that held the focus is gone, so the focus goes to the phrase it became.
  const newest = [...saved.keys()].at(-1);
  const newestLink = useRef<HTMLAnchorElement>(null);
  useEffect(() => {
    newestLink.current?.focus();
  }, [newest]);

  const body = () => {
    if (data === null) {
      return query.isError ? (
        <QueryError error={query.error} onRetry={retry} />
      ) : (
        <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
      );
    }
    const open = data.items.filter((item) => !saved.has(suggestionKey(item)));
    return (
      <>
        {[...saved].map(([key, phrase]) => (
          <p key={key} role="status" className="vocab-row">
            <span>{t("lessons.saved")}</span>
            <Link
              {...(key === newest ? { ref: newestLink } : {})}
              className="vocab-tap"
              to={`/vocabulary/collocations/${phrase.id}`}
            >
              {phrase.phrase}
            </Link>
          </p>
        ))}
        {open.length === 0 && saved.size === 0 && !data.pending ? <p>{t("lessons.none")}</p> : null}
        {open.length === 0 ? null : (
          <ul className="vocab-list">
            {open.map((item) => {
              const key = suggestionKey(item);
              return (
                <li key={key} className="vocab-card">
                  <p className="vocab-row">
                    <strong>{item.phrase}</strong>
                    <em>{t(`pattern.${item.pattern}`)}</em>
                    <Badge tone="ai">{t("ai")}</Badge>
                    {item.flags.includes("NEEDS_CHECK") ? (
                      <Badge tone="warning">{t("lessons.needsCheck")}</Badge>
                    ) : null}
                  </p>
                  <p>{item.meaning_vi}</p>
                  <Marked sentence={item.evidence} phrase={item.phrase} />
                  <div>
                    <Button
                      variant="secondary"
                      loading={saving === key}
                      onClick={() => void save(item)}
                    >
                      {t("lessons.save", { phrase: item.phrase })}
                    </Button>
                  </div>
                  {failed === key ? <p role="alert">{t("lessons.saveFailed")}</p> : null}
                </li>
              );
            })}
          </ul>
        )}
        {open.length === 0 || data.attribution === null ? null : (
          <p className="vocab-muted">{data.attribution}</p>
        )}
        {data.pending && !gaveUp ? <p role="status">{t("lessons.reading")}</p> : null}
        {gaveUp ? (
          <div>
            <Button variant="secondary" onClick={retry}>
              {t("checkAgain")}
            </Button>
          </div>
        ) : null}
        {query.isError ? <QueryError error={query.error} onRetry={retry} /> : null}
      </>
    );
  };

  return (
    <section className="vocab-stack" aria-label={t("lessons.title")}>
      <h2>{t("lessons.title")}</h2>
      {body()}
    </section>
  );
}
