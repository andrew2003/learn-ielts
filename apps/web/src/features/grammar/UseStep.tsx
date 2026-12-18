import { Badge, Button } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { errorText } from "../../api/error-text";
import { useApi } from "../../api/context";
import type { GrammarAnswer, GrammarLesson, GrammarSession } from "../../api/grammar";
import { uuidv7 } from "../../api/uuid";
import { ExerciseView } from "./exercises/ExerciseView";
import { useExplainLanguages } from "./explain-lang";
import { hasCode } from "./query";
import { localized, splitAtQuotes } from "./text";
import type { useAnswer } from "./use-answer";
import { useFeedbackPolling } from "./use-feedback-polling";
import type { SessionCache } from "./use-session-cache";

export interface UseStepProps {
  session: GrammarSession;
  lesson: GrammarLesson | null;
  answers: ReturnType<typeof useAnswer>;
  cache: SessionCache;
  onLeave: () => void;
  disabled: boolean;
}

export function UseStep({ session, lesson, answers, cache, onLeave, disabled }: UseStepProps) {
  const { t } = useTranslation("grammar");
  const languages = useExplainLanguages();
  const own = session.exercises.filter((item) => item.kind === "own_sentence");
  const byExercise = new Map(session.answers.map((item) => [item.exercise_id, item]));
  const waiting = own.some(
    (item) => byExercise.get(item.exercise_id)?.feedback?.state === "pending",
  );
  const polling = useFeedbackPolling(waiting, () => cache.reload(session.session_id));
  const allDone = own.length > 0 && own.every((item) => byExercise.has(item.exercise_id));
  return (
    <div className="grammar-stack">
      {lesson === null
        ? null
        : localized(lesson.use_task, languages).map((line) => <p key={line}>{line}</p>)}
      {own.map((exercise) => {
        const answer = byExercise.get(exercise.exercise_id);
        return (
          <ExerciseView
            key={exercise.exercise_id}
            exercise={exercise}
            answer={answer}
            pending={answers.pending.includes(exercise.exercise_id)}
            error={answers.errors[exercise.exercise_id] ?? null}
            onAnswer={(value) => {
              if (!disabled) {
                void answers.answer(exercise, value);
              }
            }}
          >
            {answer === undefined ? null : (
              <Feedback
                answer={answer}
                cache={cache}
                sessionId={session.session_id}
                timedOut={polling.timedOut && answer.feedback?.state === "pending"}
                onRetry={polling.retry}
                disabled={disabled}
              />
            )}
          </ExerciseView>
        );
      })}
      <div className="grammar-row">
        <Button variant={allDone ? "primary" : "secondary"} onClick={onLeave}>
          {t(allDone ? "lesson.next" : "use.skip")}
        </Button>
      </div>
    </div>
  );
}

interface FeedbackProps {
  answer: GrammarAnswer;
  cache: SessionCache;
  sessionId: string;
  timedOut: boolean;
  onRetry: () => void;
  disabled: boolean;
}

function Feedback({ answer, cache, sessionId, timedOut, onRetry, disabled }: FeedbackProps) {
  const { t } = useTranslation("grammar");
  const { t: apiText } = useTranslation("api");
  const api = useApi();
  const languages = useExplainLanguages();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const feedback = answer.feedback;
  if (feedback === null) {
    return null;
  }
  const toggle = async () => {
    setBusy(true);
    setMessage(null);
    try {
      if (answer.disputed) {
        await api.withdrawGrammarDispute(answer.answer_id, uuidv7());
      } else {
        await api.disputeGrammarFeedback(answer.answer_id, uuidv7());
      }
      cache.withAnswer({ ...answer, disputed: !answer.disputed });
    } catch (failure) {
      setMessage(
        hasCode(failure, "NO_FEEDBACK") ? t("feedback.noFeedback") : errorText(apiText, failure),
      );
      if (hasCode(failure, "NO_FEEDBACK")) {
        await cache.reload(sessionId).catch(() => undefined);
      }
    } finally {
      setBusy(false);
    }
  };
  const sentence = typeof answer.value === "string" ? answer.value : answer.value.join(" ");
  return (
    <div className="grammar-feedback" aria-live="polite">
      <p className="grammar-row">
        <Badge tone="ai">{t("feedback.ai")}</Badge>
        <span className="grammar-muted">{t("feedback.mayBeWrong")}</span>
      </p>
      {feedback.state === "pending" ? (
        <>
          <p role="status">{timedOut ? t("feedback.slow") : t("feedback.pending")}</p>
          {timedOut ? <Button onClick={onRetry}>{t("feedback.retry")}</Button> : null}
        </>
      ) : null}
      {feedback.state === "failed" ? <p>{t("feedback.failed")}</p> : null}
      {feedback.state === "done" ? (
        <>
          {feedback.needs_check ? (
            <p className="grammar-wrong">{t("feedback.needsCheck")}</p>
          ) : null}
          <p className="grammar-sentence">
            {splitAtQuotes(
              sentence,
              feedback.issues.map((issue) => issue.quote),
            ).map((part, index) =>
              part.quoted ? <mark key={index}>{part.text}</mark> : part.text,
            )}
          </p>
          {feedback.issues.length === 0 ? <p>{t("feedback.noIssues")}</p> : null}
          <ul className="grammar-list">
            {feedback.issues.map((issue) => (
              <li key={`${issue.quote}-${issue.error_code}`} className="grammar-card">
                <p>
                  <mark>{issue.quote}</mark> <Badge>{issue.error_code}</Badge>
                </p>
                <p>{t("feedback.correction", { text: issue.correction })}</p>
                {localized(issue.explanation, languages).map((line) => (
                  <p key={line} className="grammar-muted">
                    {line}
                  </p>
                ))}
              </li>
            ))}
          </ul>
          <Button
            variant="secondary"
            loading={busy}
            disabled={disabled}
            onClick={() => void toggle()}
          >
            {t(answer.disputed ? "feedback.withdraw" : "feedback.disagree")}
          </Button>
        </>
      ) : null}
      {message === null ? null : (
        <p className="grammar-error" role="alert">
          {message}
        </p>
      )}
    </div>
  );
}
