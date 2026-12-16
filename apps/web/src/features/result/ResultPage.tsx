import { Badge, Button, CheckboxField, EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { AttemptResult } from "../../api/practice";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { ResultRows } from "./ResultRows";
import { isGrading, useAttemptOpen, useResult } from "./use-result";
import "./result.css";

const OPEN_STATES = [
  "created",
  "sound_check",
  "listening",
  "review_2min",
  "interrupted",
  "practicing",
];

function NotSubmitted({ attemptId }: { attemptId: string }) {
  const { t } = useTranslation("result");
  const open = useAttemptOpen(attemptId, true);
  const stillOpen = open.data !== undefined && OPEN_STATES.includes(open.data.state);
  return (
    <Page title={t("title")}>
      <Notice kind="warning">
        <span role="status">{t("notSubmitted")}</span>
      </Notice>
      <p className="result-links">
        {stillOpen ? (
          <Link to={`${open.data.mode === "practice" ? "/practice" : "/exam"}/${attemptId}`}>
            {open.data.mode === "practice" ? t("backToPractice") : t("backToExam")}
          </Link>
        ) : null}
        <Link to="/library">{t("backToLibrary")}</Link>
      </p>
    </Page>
  );
}

function Summary({ result }: { result: AttemptResult }) {
  const { t } = useTranslation("result");
  const incomplete = result.flags.includes("INCOMPLETE_TEST");
  const groupsOnly = result.flags.includes("GROUP_SELECTION");
  const showBand = result.band !== undefined && !incomplete && !groupsOnly;
  return (
    <section className="result-summary" aria-label={t("summary")}>
      <p className="result-summary__score">{t("score", { raw: result.raw, max: result.max })}</p>
      {showBand ? (
        <p className="result-summary__band">
          <span>{t("band", { band: result.band?.toFixed(1) })}</span>{" "}
          <Badge tone="ai">{t("estimate")}</Badge>
        </p>
      ) : null}
      {showBand ? <p>{t("bandNote")}</p> : null}
      {!showBand && result.band_note === "BELOW_4" && !incomplete && !groupsOnly ? (
        <p className="result-summary__band">
          <span>{t("below4")}</span> <Badge tone="ai">{t("estimate")}</Badge>
        </p>
      ) : null}
      {incomplete ? <p>{t("incomplete")}</p> : null}
      {groupsOnly ? <p>{t("groupSelection")}</p> : null}
      {result.flags.includes("INTERRUPTED") ? (
        <p>
          <Badge tone="warning">{t("interrupted")}</Badge>
        </p>
      ) : null}
      {result.flags.includes("INTERRUPT_LIMIT_EXCEEDED") ? <p>{t("limitExceeded")}</p> : null}
      {result.flags.includes("TIMED_OUT") ? <p>{t("timedOut")}</p> : null}
    </section>
  );
}

function DiagnoseLink({ attemptId }: { attemptId: string }) {
  const { t } = useTranslation("result");
  const api = useApi();
  const queue = useQuery({
    queryKey: ["diagnosis-queue", attemptId],
    queryFn: () => api.listDiagnosisQueue(attemptId),
    retry: false,
  });
  if (queue.isError) {
    return (
      <p className="result-links">
        <Button
          variant="secondary"
          onClick={() => {
            void queue.refetch();
          }}
        >
          {t("diagnoseRetry")}
        </Button>
      </p>
    );
  }
  if (queue.data === undefined || queue.data.queue.length === 0) {
    return null;
  }
  const count = queue.data.queue.length + queue.data.remaining;
  return (
    <p className="result-links">
      <Link to={`/attempts/${attemptId}/diagnosis`} className="ui-button ui-button--primary">
        {t("diagnose", { count })}
      </Link>
    </p>
  );
}

function Answers({ result }: { result: AttemptResult }) {
  const { t } = useTranslation("result");
  const [wrongOnly, setWrongOnly] = useState(false);
  const parts = useMemo(() => {
    const byPart = new Map<number, AttemptResult["questions"]>();
    for (const row of [...result.questions].sort((a, b) => a.number - b.number)) {
      if (wrongOnly && row.correct) {
        continue;
      }
      byPart.set(row.part, [...(byPart.get(row.part) ?? []), row]);
    }
    return [...byPart.entries()].sort(([a], [b]) => a - b);
  }, [result.questions, wrongOnly]);
  return (
    <>
      <CheckboxField
        label={t("wrongOnly")}
        checked={wrongOnly}
        onChange={(event) => {
          setWrongOnly(event.target.checked);
        }}
      />
      {parts.length === 0 ? <p role="status">{t("allCorrect")}</p> : null}
      {parts.map(([part, rows]) => (
        <ResultRows key={part} part={part} rows={rows} />
      ))}
    </>
  );
}

export function ResultPage() {
  const { attemptId = "" } = useParams();
  const { t } = useTranslation("result");
  const result = useResult(attemptId);

  if (result.isPending) {
    return (
      <Page title={t("title")}>
        {isGrading(result.failureReason) ? (
          <Notice kind="info">
            <span role="status">{t("grading")}</span>
          </Notice>
        ) : (
          <LoadingState
            label={t("states.loading", { ns: "app" })}
            retryLabel={t("states.retry", { ns: "app" })}
          />
        )}
      </Page>
    );
  }
  if (result.isError) {
    const error = result.error;
    if (error instanceof ApiError && error.status === 404) {
      return <NotFoundPage />;
    }
    if (error instanceof ApiError && error.code === "NOT_SUBMITTED") {
      return <NotSubmitted attemptId={attemptId} />;
    }
    if (isGrading(error)) {
      return (
        <Page title={t("title")}>
          <Notice kind="info">
            <span role="status">{t("gradingLate")}</span>
          </Notice>
          <Button
            onClick={() => {
              void result.refetch();
            }}
          >
            {t("states.retry", { ns: "app" })}
          </Button>
        </Page>
      );
    }
    return (
      <Page title={t("title")}>
        <QueryError
          error={error}
          onRetry={() => {
            void result.refetch();
          }}
        />
      </Page>
    );
  }
  const data = result.data;
  return (
    <Page title={t("title")}>
      <Summary result={data} />
      {data.highlighted_words === undefined || data.highlighted_words.length === 0 ? null : (
        <section aria-labelledby="result-words">
          <h2 id="result-words">{t("words")}</h2>
          <ul className="result-words">
            {data.highlighted_words.map((word) => (
              <li key={word}>{word}</li>
            ))}
          </ul>
        </section>
      )}
      {data.questions.length === 0 ? (
        <EmptyState message={t("empty")} />
      ) : (
        <Answers result={data} />
      )}
      {data.state === "graded" && data.questions.some((row) => !row.correct) ? (
        <DiagnoseLink attemptId={attemptId} />
      ) : null}
      <p className="result-links">
        <Link to="/library">{t("backToLibrary")}</Link>
      </p>
    </Page>
  );
}
