import { Button, LoadingState, Notice } from "@learn-ielts/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useReducer, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate, useParams } from "react-router";

import { useApi } from "../../api/context";
import { uuidv7 } from "../../api/uuid";
import { Page } from "../../app/Page";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { dictationPath, shadowingPath } from "../listening/routes";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { AddedWords } from "./AddedWords";
import type { AddedWordsState } from "./AddedWords";
import { initialFacts, reduceFacts, toFacts } from "./diagnosis-state";
import { readAddUnknownWords, writeAddUnknownWords } from "./prefs";
import { ProblemState, diagnosisProblem } from "./ProblemState";
import type { FixChoice } from "./steps";
import { CauseStep, KeywordsStep, ListenStep, LookStep, useCauseSuggestion } from "./steps";
import { queueKey } from "./use-diagnosis-queue";
import "./diagnosis.css";

type StepName = "look" | "keywords" | "listen" | "cause";

export function DiagnosisQuestionPage() {
  const { attemptId, questionId } = useParams();
  if (attemptId === undefined || questionId === undefined) {
    return <NotFoundPage />;
  }
  return <QuestionScreen key={questionId} attemptId={attemptId} questionId={questionId} />;
}

function QuestionScreen({ attemptId, questionId }: { attemptId: string; questionId: string }) {
  const { t } = useTranslation("diagnosis");
  const api = useApi();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const online = useOnlineStatus();
  const opId = useRef(uuidv7());
  const startedAt = useRef(performance.now());
  const [facts, dispatch] = useReducer(reduceFacts, undefined, initialFacts);
  const [step, setStep] = useState<StepName>("look");
  const [chosen, setChosen] = useState<string | null>(null);
  const [fix, setFix] = useState<FixChoice>({ kind: "none", state: "later" });
  const [addWords, setAddWords] = useState(readAddUnknownWords);
  const stepTitle = useRef<HTMLHeadingElement>(null);
  const shownStep = useRef(step);
  // The button that finished a step is gone: the title of the new step takes the focus.
  useEffect(() => {
    if (shownStep.current !== step) {
      shownStep.current = step;
      stepTitle.current?.focus();
    }
  }, [step]);

  const prompt = useQuery({
    queryKey: ["diagnosis-prompt", attemptId, questionId],
    queryFn: () => api.getDiagnosisPrompt(attemptId, questionId),
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const result = useQuery({
    queryKey: ["diagnosis-result", attemptId],
    queryFn: () => api.getAttemptResult(attemptId),
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const hasEvidence = prompt.data?.has_evidence === true;
  const content = useQuery({
    queryKey: ["diagnosis-content", attemptId],
    queryFn: () => api.getAttemptContent(attemptId),
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    enabled: hasEvidence,
  });
  const keywords = (prompt.data?.keywords ?? []).slice(0, 3).map((keyword) => keyword.word);
  const suggestion = useCauseSuggestion(
    attemptId,
    questionId,
    prompt.data?.first_suggestion,
    facts,
    keywords,
    step === "cause" && prompt.isSuccess,
  );
  const save = useMutation({
    mutationFn: () =>
      api.saveDiagnosis(
        attemptId,
        questionId,
        {
          ...toFacts(facts, keywords),
          op_id: opId.current,
          transcript_shown_after: facts.transcriptShownAfter,
          final_cause: selected ?? "",
          fix,
          duration_ms: Math.round(performance.now() - startedAt.current),
          add_unknown_words: addWords,
        },
        uuidv7(),
      ),
    onSuccess: async () => {
      const sectionId = content.data?.section_id;
      const sentence = prompt.data?.evidence?.sentence_id;
      if (fix.kind === "dictation" && fix.state === "now" && sectionId !== undefined) {
        void navigate(dictationPath(sectionId, sentence ?? undefined));
        return;
      }
      if (fix.kind === "shadowing" && fix.state === "now" && sectionId !== undefined) {
        void navigate(shadowingPath(sectionId, sentence ?? undefined));
        return;
      }
      const queue = await api.listDiagnosisQueue(attemptId);
      queryClient.setQueryData(queueKey(attemptId), queue);
      const next = queue.queue.find(
        (item) => item.state === "pending" && item.question_id !== questionId,
      );
      const added: AddedWordsState = {
        addedWords: addWords ? keywords.filter((word) => facts.known[word] === false) : [],
      };
      void navigate(
        next === undefined
          ? `/attempts/${attemptId}/diagnosis`
          : `/attempts/${attemptId}/diagnosis/${next.question_id}`,
        { state: added },
      );
    },
  });

  const title = t("question.title");
  if (prompt.isPending || result.isPending) {
    return (
      <Page title={title}>
        <LoadingState
          label={t("loading")}
          retryLabel={t("retry")}
          onRetry={() => {
            void prompt.refetch();
            void result.refetch();
          }}
        />
      </Page>
    );
  }
  const failure = prompt.error ?? result.error;
  if (prompt.isError || result.isError) {
    return (
      <Page title={title}>
        <ProblemState
          error={failure}
          attemptId={attemptId}
          onRetry={() => {
            void prompt.refetch();
            void result.refetch();
          }}
        />
      </Page>
    );
  }
  const data = prompt.data;
  const ids = [questionId, ...data.pair_question_ids];
  const rows = ids.flatMap((id) => result.data.questions.filter((row) => row.question_id === id));
  const steps: StepName[] = [
    "look",
    ...(keywords.length > 0 ? (["keywords"] as const) : []),
    ...(hasEvidence ? (["listen"] as const) : []),
    "cause",
  ];
  const at = steps.indexOf(step);
  const go = (delta: number) => {
    const next = steps[at + delta];
    if (next !== undefined) {
      setStep(next);
    }
  };
  const selected = chosen ?? suggestion.result?.suggestion?.cause ?? null;
  const excluded = (suggestion.result?.excluded ?? data.first_suggestion.excluded ?? null) !== null;
  const sectionId = content.data?.section_id;
  return (
    <Page title={t("question.heading", { numbers: rows.map((row) => row.number).join(", ") })}>
      <ol className="diagnosis-steps" aria-label={t("steps.label")}>
        {steps.map((name, index) => (
          <li key={name} {...(name === step ? { "aria-current": "step" as const } : {})}>
            {t("steps.item", { index: index + 1, name: t(`steps.${name}`) })}
          </li>
        ))}
      </ol>
      {!online ? <Notice kind="warning">{t("offline")}</Notice> : null}
      <AddedWords />
      <h2 ref={stepTitle} tabIndex={-1} className="diagnosis-step__title">
        {t(`steps.${step}`)}
      </h2>
      {step === "look" ? (
        <LookStep rows={rows} prompt={data} facts={facts} dispatch={dispatch} excluded={excluded} />
      ) : null}
      {step === "keywords" ? (
        <KeywordsStep
          words={keywords}
          facts={facts}
          dispatch={dispatch}
          addWords={addWords}
          onAddWords={(add) => {
            setAddWords(add);
            writeAddUnknownWords(add);
          }}
          onDone={() => {
            go(1);
          }}
          onBack={() => {
            go(-1);
          }}
        />
      ) : null}
      {step === "listen" ? (
        content.isError ? (
          <ProblemState
            error={content.error}
            attemptId={attemptId}
            onRetry={() => {
              void content.refetch();
            }}
          />
        ) : sectionId === undefined ? (
          <LoadingState label={t("loading")} retryLabel={t("retry")} />
        ) : (
          <ListenStep
            sectionId={sectionId}
            prompt={data}
            facts={facts}
            dispatch={dispatch}
            attemptId={attemptId}
          />
        )
      ) : null}
      {step === "cause" ? (
        <CauseStep
          attemptId={attemptId}
          suggestion={suggestion}
          selected={selected}
          onChoose={setChosen}
          fix={fix}
          onFix={setFix}
        />
      ) : null}
      {save.isError ? (
        diagnosisProblem(save.error) === "OTHER" ? (
          <ProblemState
            error={save.error}
            attemptId={attemptId}
            onRetry={() => {
              save.mutate();
            }}
          />
        ) : (
          <ProblemState error={save.error} attemptId={attemptId} />
        )
      ) : null}
      <div className="diagnosis-nav">
        {at > 0 && step !== "keywords" ? (
          <Button
            variant="secondary"
            onClick={() => {
              go(-1);
            }}
          >
            {t("back")}
          </Button>
        ) : null}
        {step === "cause" ? (
          <Button
            loading={save.isPending}
            disabled={selected === null}
            onClick={() => {
              save.mutate();
            }}
          >
            {t("save")}
          </Button>
        ) : step === "keywords" ? null : (
          <Button
            onClick={() => {
              go(1);
            }}
          >
            {t("next")}
          </Button>
        )}
      </div>
    </Page>
  );
}
