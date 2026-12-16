import {
  Button,
  EmptyState,
  LoadingState,
  Notice,
  OfflineBanner,
  SelectField,
} from "@learn-ielts/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { ErrorInstance } from "../../api/learning";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { formatDate } from "../import/format";
import { excludedKey, causeKey, LISTENING_CAUSES } from "./pattern-text";
import { AnswerLine } from "./PatternExample";
import { PatternName, Reasons, RecentCount, StatusBadge } from "./PatternParts";
import { tabPath } from "./paths";
import { useCauseChange } from "./use-cause-change";
import { useMe } from "./use-me";
import { useStatusChange } from "./use-status-change";
import "./errors.css";

function CauseEditor({
  row,
  offline,
  change,
}: {
  row: ErrorInstance;
  offline: boolean;
  change: ReturnType<typeof useCauseChange>;
}) {
  const { t } = useTranslation("errors");
  const current = row.cause ?? "";
  const [choice, setChoice] = useState(current);
  const options: string[] = [...LISTENING_CAUSES];
  if (current !== "" && !options.includes(current)) {
    options.unshift(current);
  }
  const problem = change.problems[row.id];
  return (
    <div className="error-actions">
      <SelectField
        label={t("detail.cause")}
        value={choice}
        onChange={(event) => {
          setChoice(event.target.value);
        }}
      >
        {current === "" ? <option value="">{t("other")}</option> : null}
        {options.map((cause) => (
          <option key={cause} value={cause}>
            {t(causeKey(cause))}
          </option>
        ))}
      </SelectField>
      <Button
        variant="secondary"
        loading={change.pending.includes(row.id)}
        disabled={offline || choice === "" || choice === current}
        onClick={() => {
          void change.run(row.id, choice);
        }}
      >
        {t("detail.change")}
      </Button>
      {problem === undefined ? null : <span role="alert">{t(`detail.problem.${problem}`)}</span>}
      {change.saved[row.id] !== undefined && problem === undefined ? (
        <span role="status">{t("detail.saved")}</span>
      ) : null}
    </div>
  );
}

export function PatternDetailPage() {
  const { t, i18n } = useTranslation("errors");
  const { patternId } = useParams();
  const api = useApi();
  const me = useMe();
  const online = useOnlineStatus();
  const change = useCauseChange();
  const status = useStatusChange();
  const id = patternId ?? "";
  const query = useInfiniteQuery({
    queryKey: ["error-pattern", id],
    enabled: patternId !== undefined,
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) => api.getErrorPattern(id, pageParam),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
    retry: false,
  });
  const title = t("detail.title");
  if (patternId === undefined) {
    return <NotFoundPage />;
  }
  if (query.isPending) {
    return (
      <Page title={title}>
        <LoadingState
          label={t("loading")}
          retryLabel={t("retry")}
          onRetry={() => void query.refetch()}
        />
      </Page>
    );
  }
  if (query.isError && query.data === undefined) {
    if (query.error instanceof ApiError && query.error.status === 404) {
      return <NotFoundPage />;
    }
    return (
      <Page title={title}>
        <QueryError error={query.error} onRetry={() => void query.refetch()} />
      </Page>
    );
  }
  const pattern = query.data.pages[0]?.pattern;
  const rows = query.data.pages.flatMap((page) => page.items);
  if (pattern === undefined) {
    return <NotFoundPage />;
  }
  return (
    <Page title={title}>
      {online ? null : <OfflineBanner>{t("offline")}</OfflineBanner>}
      <p>
        <Link to={tabPath("all")}>{t("detail.back")}</Link>
      </p>
      <section className="error-card" aria-label={t("detail.pattern")}>
        <h2 className="error-card__title">
          <PatternName pattern={pattern} />
        </h2>
        <p>
          <StatusBadge status={pattern.status} />
        </p>
        <RecentCount count={pattern.count_7d} />
        <Reasons reasons={pattern.reasons} />
        {pattern.status === "fixed" ? (
          <Button
            variant="secondary"
            loading={status.pending.includes(pattern.id)}
            disabled={!online}
            onClick={() => {
              void status.run(pattern.id, "reopen");
            }}
          >
            {t("reopen")}
          </Button>
        ) : null}
        {status.problem === null ? null : (
          <Notice kind="warning">
            <span role="alert">{t(`problem.${status.problem.kind}`)}</span>
          </Notice>
        )}
      </section>
      {rows.length === 0 ? (
        <EmptyState message={t("detail.empty")} />
      ) : (
        <ol className="error-timeline" aria-label={t("detail.timeline")}>
          {rows.map((original) => {
            const row = change.saved[original.id] ?? original;
            const reason = row.removed_reason ?? row.excluded_reason;
            return (
              <li key={row.id} className="error-card">
                <p>
                  {formatDate(row.occurred_at, i18n.language, me?.tz)}
                  {" · "}
                  {row.part === null
                    ? t("example.question", { number: row.question_number })
                    : t("example.questionPart", { number: row.question_number, part: row.part })}
                  {" · "}
                  {t(`mode.${row.mode}`)}
                </p>
                {reason === null ? null : (
                  <p>{t("detail.notCounted", { reason: t(excludedKey(reason)) })}</p>
                )}
                <CauseEditor
                  key={`${row.id}:${row.cause ?? ""}`}
                  row={row}
                  offline={!online}
                  change={change}
                />
                <AnswerLine instance={row} />
                <div className="error-actions">
                  <Link to={`/attempts/${row.attempt_id}/result`}>{t("detail.result")}</Link>
                  {row.skill === "listening" ? (
                    <Link to={`/listening/sections/${row.section_id}`}>{t("detail.tool")}</Link>
                  ) : null}
                </div>
              </li>
            );
          })}
        </ol>
      )}
      {query.isError ? (
        <QueryError error={query.error} onRetry={() => void query.fetchNextPage()} />
      ) : null}
      {query.hasNextPage ? (
        <Button
          variant="secondary"
          loading={query.isFetchingNextPage}
          onClick={() => void query.fetchNextPage()}
        >
          {t("loadMore")}
        </Button>
      ) : null}
    </Page>
  );
}
