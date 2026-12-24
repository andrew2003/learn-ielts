import {
  Button,
  Dialog,
  EmptyState,
  LoadingState,
  Notice,
  OfflineBanner,
  PageHeading,
  ProgressBar,
} from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { errorText } from "../../api/error-text";
import { useApi } from "../../api/context";
import type {
  GrammarLesson,
  GrammarSession,
  GrammarSessionMode,
  LessonStep,
} from "../../api/grammar";
import { uuidv7 } from "../../api/uuid";
import { APP_NAME } from "../../app/app-name";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { useExplainLanguages } from "./explain-lang";
import { OfflineLesson, unreachable } from "./OfflineGrammar";
import { PracticeStep } from "./PracticeStep";
import { ExamplesStep, RuleStep } from "./ReadingSteps";
import { STEPS, grammarKeys, hasCode, isNotFound } from "./query";
import { titleOf } from "./text";
import { useAnswer } from "./use-answer";
import { useSessionCache } from "./use-session-cache";
import { UseStep } from "./UseStep";
import { WrapUpStep } from "./WrapUpStep";
import "./grammar.css";

const REVIEW_STEPS: readonly LessonStep[] = ["practice", "use", "wrap_up"];

export const LessonRoute = () => <LessonLoader mode="lesson" />;
export const ReviewRoute = () => <LessonLoader mode="review" />;

function LessonLoader({ mode }: { mode: GrammarSessionMode }) {
  const { topicCode = "" } = useParams();
  return <Loaded key={`${mode}:${topicCode}`} mode={mode} topicCode={topicCode} />;
}

function Loaded({ mode, topicCode }: { mode: GrammarSessionMode; topicCode: string }) {
  const { t } = useTranslation("grammar");
  const api = useApi();
  const languages = useExplainLanguages();
  const online = useOnlineStatus();
  const startKey = useRef(uuidv7());
  const lesson = useQuery({
    queryKey: grammarKeys.lesson(topicCode),
    queryFn: () => api.getGrammarLesson(topicCode),
    enabled: mode === "lesson",
  });
  const session = useQuery({
    queryKey: grammarKeys.session(mode, topicCode),
    queryFn: () => api.startGrammarSession({ topic_code: topicCode, mode }, startKey.current),
    staleTime: Infinity,
    gcTime: 0,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const title =
    lesson.data === undefined
      ? t("lesson.title", { code: topicCode })
      : titleOf(lesson.data.title, languages);

  const offline = unreachable(session.data, session.error, online);
  useEffect(() => {
    if (!offline) {
      document.title = `${title} · ${APP_NAME}`;
    }
  }, [title, offline]);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  if (offline) {
    return <OfflineLesson topicCode={topicCode} />;
  }

  const lessonError = mode === "lesson" ? lesson.error : null;
  const missing = isNotFound(lessonError) || isNotFound(session.error);
  const failure = lessonError ?? session.error;
  let body;
  if (missing) {
    body = (
      <EmptyState
        message={t("lesson.preparing")}
        action={
          <Link className="ui-button ui-button--primary" to="/grammar/topics">
            {t("lesson.toMap")}
          </Link>
        }
      />
    );
  } else if (failure !== null) {
    body = (
      <QueryError
        error={failure}
        onRetry={() => {
          void lesson.refetch();
          void session.refetch();
        }}
      />
    );
  } else if (session.data === undefined || (mode === "lesson" && lesson.data === undefined)) {
    body = <LoadingState label={t("loading")} retryLabel={t("retry")} />;
  } else {
    body = (
      <LessonView
        mode={mode}
        topicCode={topicCode}
        session={session.data}
        lesson={lesson.data ?? null}
      />
    );
  }
  return (
    <>
      <PageHeading ref={heading} focusable>
        {title}
      </PageHeading>
      {body}
    </>
  );
}

interface LessonViewProps {
  mode: GrammarSessionMode;
  topicCode: string;
  session: GrammarSession;
  lesson: GrammarLesson | null;
}

function LessonView({ mode, topicCode, session, lesson }: LessonViewProps) {
  const { t } = useTranslation("grammar");
  const { t: apiText } = useTranslation("api");
  const api = useApi();
  const online = useOnlineStatus();
  const cache = useSessionCache(mode, topicCode);
  const answers = useAnswer(session, cache);
  const steps = mode === "lesson" ? STEPS : REVIEW_STEPS;
  const stored = session.state === "finished" ? "wrap_up" : session.step;
  const step = steps.includes(stored) ? stored : (steps[0] ?? "practice");
  const at = steps.indexOf(step);
  const [moving, setMoving] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const stepHeading = useRef<HTMLHeadingElement>(null);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    stepHeading.current?.focus();
  }, [step]);

  const go = async (target: LessonStep) => {
    setMoving(true);
    setProblem(null);
    try {
      cache.replace(await api.updateGrammarSession(session.session_id, { step: target }, uuidv7()));
    } catch (failure) {
      setProblem(errorText(apiText, failure));
      if (hasCode(failure, "SESSION_FINISHED")) {
        await cache.reload(session.session_id).catch(() => undefined);
      }
    } finally {
      setMoving(false);
    }
  };
  const after = (current: LessonStep): LessonStep => steps[steps.indexOf(current) + 1] ?? "wrap_up";
  const before = steps[at - 1];
  const hasOwn = session.exercises.some((item) => item.kind === "own_sentence");
  const afterPractice = mode === "review" && !hasOwn ? "wrap_up" : after("practice");
  const disabled = !online || moving;
  const label = t(`step.${step}`);

  return (
    <div className="grammar-stack">
      {online ? null : <OfflineBanner>{t("offline")}</OfflineBanner>}
      <StepBar steps={steps} current={step} />
      <p className="grammar-muted" aria-live="polite">
        {t("lesson.stepOf", { current: at + 1, total: steps.length, name: label })}
      </p>
      <ProgressBar label={t("lesson.progress")} value={at + 1} max={steps.length} />
      <h2 ref={stepHeading} tabIndex={-1}>
        {label}
      </h2>
      {problem === null ? null : <Notice kind="error">{problem}</Notice>}
      {answers.notice === null ? null : <Notice kind="warning">{answers.notice}</Notice>}
      {mode === "review" && step === "practice" ? <RuleDialog topicCode={topicCode} /> : null}
      {step === "examples" && lesson !== null ? <ExamplesStep lesson={lesson} /> : null}
      {step === "rule" && lesson !== null ? <RuleStep lesson={lesson} /> : null}
      {step === "practice" ? (
        <PracticeStep
          session={session}
          answers={answers}
          disabled={disabled}
          onDone={() => void go(afterPractice)}
        />
      ) : null}
      {step === "use" ? (
        <UseStep
          session={session}
          lesson={lesson}
          answers={answers}
          cache={cache}
          disabled={!online}
          onLeave={() => void go("wrap_up")}
        />
      ) : null}
      {step === "wrap_up" ? <WrapUpStep session={session} cache={cache} /> : null}
      {step === "examples" || step === "rule" ? (
        <div className="grammar-row">
          {before === undefined ? null : (
            <Button variant="secondary" disabled={disabled} onClick={() => void go(before)}>
              {t("lesson.back")}
            </Button>
          )}
          <Button disabled={disabled} onClick={() => void go(after(step))}>
            {t("lesson.next")}
          </Button>
        </div>
      ) : null}
      {step === "practice" && mode === "lesson" && before !== undefined ? (
        <Button variant="secondary" disabled={disabled} onClick={() => void go(before)}>
          {t("lesson.back")}
        </Button>
      ) : null}
    </div>
  );
}

function StepBar({ steps, current }: { steps: readonly LessonStep[]; current: LessonStep }) {
  const { t } = useTranslation("grammar");
  return (
    <ol className="grammar-steps" aria-label={t("lesson.steps")}>
      {steps.map((step) => (
        <li
          key={step}
          className="grammar-steps__item"
          aria-current={step === current ? "step" : undefined}
        >
          {t(`step.${step}`)}
        </li>
      ))}
    </ol>
  );
}

/** The rule of a reviewed topic, read in a dialog without leaving the review. */
function RuleDialog({ topicCode }: { topicCode: string }) {
  const { t } = useTranslation("grammar");
  const api = useApi();
  const [open, setOpen] = useState(false);
  const lesson = useQuery({
    queryKey: grammarKeys.lesson(topicCode),
    queryFn: () => api.getGrammarLesson(topicCode),
    enabled: open,
  });
  return (
    <>
      <Button
        variant="secondary"
        onClick={() => {
          setOpen(true);
        }}
      >
        {t("review.showRule")}
      </Button>
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title={t("step.rule")}
        description={t("review.ruleDescription")}
        closeLabel={t("close")}
      >
        {lesson.data !== undefined ? <RuleStep lesson={lesson.data} /> : null}
        {lesson.isError && isNotFound(lesson.error) ? <p>{t("lesson.preparing")}</p> : null}
        {lesson.isError && !isNotFound(lesson.error) ? (
          <QueryError
            error={lesson.error}
            onRetry={() => {
              void lesson.refetch();
            }}
          />
        ) : null}
        {lesson.isLoading ? <p role="status">{t("loading")}</p> : null}
      </Dialog>
    </>
  );
}
