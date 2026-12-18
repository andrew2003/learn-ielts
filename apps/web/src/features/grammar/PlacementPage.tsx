import { Button, EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { GrammarAnswerValue, GrammarPlacement } from "../../api/grammar";
import { uuidv7 } from "../../api/uuid";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { useExplainLanguages } from "./explain-lang";
import { EXERCISE_KINDS } from "./exercises/ExerciseView";
import { localized } from "./text";
import "./grammar.css";

export const PLACEMENT_KEY = ["grammar-placement"] as const;

export function usePlacement() {
  const api = useApi();
  return useQuery<GrammarPlacement>({
    queryKey: PLACEMENT_KEY,
    queryFn: () => api.getGrammarPlacement(),
    retry: false,
  });
}

function Result({ state, level }: { state: "done" | "skipped"; level: number | null }) {
  const { t } = useTranslation("grammar");
  return (
    <div className="grammar-stack">
      <p role="status">
        {state === "done" && level !== null
          ? t("placement.result", { level })
          : t("placement.skippedResult")}
      </p>
      <p>{t("placement.everyTopicOpen")}</p>
      <p>
        <Link to="/grammar/topics" className="ui-button ui-button--secondary">
          {t("placement.back")}
        </Link>
      </p>
    </div>
  );
}

export function PlacementPage() {
  const { t } = useTranslation("grammar");
  const placement = usePlacement();
  const api = useApi();
  const queryClient = useQueryClient();
  const { shortcuts } = useSettings();
  const languages = useExplainLanguages();
  const [index, setIndex] = useState(0);
  const [given, setGiven] = useState<{ exercise_id: string; value: GrammarAnswerValue }[]>([]);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<unknown>(null);
  const [outcome, setOutcome] = useState<{
    state: "done" | "skipped";
    level: number | null;
  } | null>(null);

  const finish = async (answers: typeof given) => {
    setSaving(true);
    setFailure(null);
    try {
      const body = answers.length === 0 ? ({ skip: true } as const) : { answers };
      const result = await api.placeGrammarLevel(body, uuidv7());
      setOutcome(result.state === "not_done" ? null : { state: result.state, level: result.level });
      void queryClient.invalidateQueries({ queryKey: PLACEMENT_KEY });
    } catch (error) {
      setFailure(error);
    } finally {
      setSaving(false);
    }
  };

  let body;
  if (placement.isPending) {
    body = <LoadingState label={t("placement.loading")} retryLabel={t("placement.retry")} />;
  } else if (placement.isError) {
    const unavailable =
      !(placement.error instanceof ApiError) ||
      placement.error.status === 404 ||
      placement.error.status >= 500;
    body = unavailable ? (
      <EmptyState
        message={t("placement.unavailable")}
        action={
          <Link to="/grammar/topics" className="ui-button ui-button--secondary">
            {t("placement.later")}
          </Link>
        }
      />
    ) : (
      <QueryError
        error={placement.error}
        onRetry={() => {
          void placement.refetch();
        }}
      />
    );
  } else if (outcome !== null) {
    body = <Result {...outcome} />;
  } else if (placement.data.state !== "not_done") {
    body = <Result state={placement.data.state} level={placement.data.level} />;
  } else {
    const questions = placement.data.questions.filter((item) => item.kind !== "own_sentence");
    const current = questions[index];
    if (current === undefined) {
      body = <EmptyState message={t("placement.unavailable")} />;
    } else {
      const Kind = EXERCISE_KINDS[current.kind];
      const last = index === questions.length - 1;
      const advance = (answers: typeof given) => {
        if (last) {
          void finish(answers);
        } else {
          setIndex(index + 1);
        }
      };
      body = (
        <section className="grammar-stack" aria-label={t("placement.question")}>
          <p className="grammar-muted">
            {t("practice.counter", { current: index + 1, total: questions.length })}
          </p>
          {localized(current.instruction, languages).map((line) => (
            <p key={line} className="grammar-instruction">
              {line}
            </p>
          ))}
          <Kind
            key={current.exercise_id}
            exercise={current}
            locked={saving}
            previous={undefined}
            shortcuts={shortcuts}
            submit={(value) => {
              const next = [
                ...given.filter((a) => a.exercise_id !== current.exercise_id),
                { exercise_id: current.exercise_id, value },
              ];
              setGiven(next);
              advance(next);
            }}
          />
          {failure === null ? null : <QueryError error={failure} />}
          <div className="grammar-row">
            <Button
              variant="secondary"
              loading={saving}
              onClick={() => {
                advance(given);
              }}
            >
              {t("placement.skipQuestion")}
            </Button>
            <Button
              variant="secondary"
              loading={saving}
              onClick={() => {
                void finish([]);
              }}
            >
              {t("placement.skipAll")}
            </Button>
          </div>
        </section>
      );
    }
  }
  return (
    <Page title={t("placement.title")}>
      <Notice kind="info">{t("placement.lead")}</Notice>
      {body}
    </Page>
  );
}
