import { Badge, Button, EmptyState, LoadingState, Notice, SegmentedControl } from "@learn-ielts/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { errorText } from "../../api/error-text";
import { useApi } from "../../api/context";
import type {
  GrammarOrder,
  GrammarTopicList,
  GrammarTopicSummary,
  TopicOrderMode,
} from "../../api/grammar";
import { uuidv7 } from "../../api/uuid";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { useExplainLanguages } from "./explain-lang";
import { MasteryBadge } from "./labels";
import { OfflineTopics, unreachable } from "./OfflineGrammar";
import { grammarKeys } from "./query";
import { formatDate, titleOf } from "./text";

const LEVELS = [1, 2, 3, 4];
const MODES: TopicOrderMode[] = ["map", "errors_first", "custom"];

export function TopicsTab() {
  const { t } = useTranslation("grammar");
  const { t: apiText } = useTranslation("api");
  const api = useApi();
  const queries = useQueryClient();
  const online = useOnlineStatus();
  const languages = useExplainLanguages();
  const { language } = useSettings();
  const [draft, setDraft] = useState<string[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const query = useQuery({ queryKey: grammarKeys.topics, queryFn: () => api.listGrammarTopics() });
  const save = useMutation({
    mutationFn: (body: { mode: TopicOrderMode; topic_codes?: string[] }) =>
      api.setGrammarOrder(body, uuidv7()),
    onSuccess: (order: GrammarOrder) => {
      queries.setQueryData<GrammarTopicList>(grammarKeys.topics, (old) => {
        if (old === undefined) {
          return old;
        }
        const known = new Map(old.items.map((topic) => [topic.code, topic]));
        return {
          order_mode: order.mode,
          items: order.topic_codes.flatMap((code) => known.get(code) ?? []),
        };
      });
      setDraft(null);
      setProblem(null);
    },
    onError: (failure) => {
      setProblem(errorText(apiText, failure));
    },
  });
  const retry = () => void query.refetch();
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
  const list = query.data;
  if (list.items.length === 0) {
    return (
      <EmptyState
        message={t("topics.empty")}
        action={
          <Link className="ui-button ui-button--primary" to="/grammar/today">
            {t("topics.toToday")}
          </Link>
        }
      />
    );
  }
  const byCode = new Map(list.items.map((topic) => [topic.code, topic]));
  const ordered: GrammarTopicSummary[] =
    draft === null ? list.items : draft.flatMap((code) => byCode.get(code) ?? []);
  const editing = draft !== null || list.order_mode === "custom";
  const mode: TopicOrderMode = draft !== null ? "custom" : list.order_mode;
  const ready = list.items.filter((topic) => topic.available).length;
  const now = Date.now();

  const move = (code: string, by: -1 | 1) => {
    const codes = draft ?? ordered.map((topic) => topic.code);
    const here = byCode.get(code);
    const from = codes.indexOf(code);
    let to = from + by;
    while (to >= 0 && to < codes.length && byCode.get(codes[to] ?? "")?.level !== here?.level) {
      to += by;
    }
    if (to < 0 || to >= codes.length) {
      return;
    }
    const next = [...codes];
    [next[from], next[to]] = [next[to] ?? code, next[from] ?? code];
    setDraft(next);
  };

  return (
    <div className="grammar-stack">
      <p>{t("topics.ready", { ready, total: list.items.length })}</p>
      <p className="grammar-muted">{t("mastery.usableNote")}</p>
      <SegmentedControl
        label={t("topics.order")}
        options={MODES.map((value) => ({ value, label: t(`topics.mode.${value}`) }))}
        value={mode}
        onChange={(next) => {
          if (next === "custom") {
            setDraft(list.items.map((topic) => topic.code));
          } else {
            setDraft(null);
            save.mutate({ mode: next });
          }
        }}
      />
      {problem === null ? null : <Notice kind="error">{problem}</Notice>}
      {editing ? (
        <div className="grammar-row">
          <Button
            loading={save.isPending}
            disabled={!online || draft === null}
            onClick={() => {
              if (draft !== null) {
                save.mutate({ mode: "custom", topic_codes: draft });
              }
            }}
          >
            {t("topics.save")}
          </Button>
        </div>
      ) : null}
      {LEVELS.map((level) => {
        const rows = ordered.filter((topic) => topic.level === level);
        if (rows.length === 0) {
          return null;
        }
        return (
          <section key={level} aria-labelledby={`grammar-level-${String(level)}`}>
            <h2 id={`grammar-level-${String(level)}`}>{t(`topics.level.${String(level)}`)}</h2>
            <ul className="grammar-list">
              {rows.map((topic, at) => {
                const title = titleOf(topic.title, languages);
                const due =
                  topic.next_review_at !== null && new Date(topic.next_review_at).getTime() <= now;
                return (
                  <li key={topic.code} className="grammar-card grammar-topic">
                    <div className="grammar-row">
                      <Badge>{topic.code}</Badge>
                      {topic.available ? (
                        <Link to={`/grammar/lesson/${topic.code}`}>{title}</Link>
                      ) : (
                        <span aria-disabled="true">{title}</span>
                      )}
                      <MasteryBadge level={topic.mastery} />
                      {topic.available ? null : <Badge>{t("topics.preparing")}</Badge>}
                    </div>
                    {topic.next_review_at === null ? null : (
                      <p className="grammar-muted">
                        {t("topics.nextReview", {
                          date: formatDate(topic.next_review_at, language),
                        })}
                      </p>
                    )}
                    <div className="grammar-row">
                      {due && topic.available ? (
                        <Link
                          className="ui-button ui-button--secondary"
                          to={`/grammar/review/${topic.code}`}
                        >
                          {t("topics.review")}
                          <span className="ui-visually-hidden"> {title}</span>
                        </Link>
                      ) : null}
                      {topic.available ? (
                        <>
                          <Link
                            className="ui-button ui-button--secondary"
                            to={`/grammar/play/fix-error/${topic.code}`}
                            aria-label={t("game.linkLabel", { game: t("game.fixError"), title })}
                          >
                            {t("game.fixError")}
                          </Link>
                          <Link
                            className="ui-button ui-button--secondary"
                            to={`/grammar/play/build-sentence/${topic.code}`}
                            aria-label={t("game.linkLabel", {
                              game: t("game.buildSentence"),
                              title,
                            })}
                          >
                            {t("game.buildSentence")}
                          </Link>
                        </>
                      ) : null}
                      {editing ? (
                        <>
                          <Button
                            variant="secondary"
                            disabled={at === 0}
                            aria-label={t("topics.up", { title })}
                            onClick={() => {
                              move(topic.code, -1);
                            }}
                          >
                            {t("topics.upShort")}
                          </Button>
                          <Button
                            variant="secondary"
                            disabled={at === rows.length - 1}
                            aria-label={t("topics.down", { title })}
                            onClick={() => {
                              move(topic.code, 1);
                            }}
                          >
                            {t("topics.downShort")}
                          </Button>
                        </>
                      ) : null}
                    </div>
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </div>
  );
}
