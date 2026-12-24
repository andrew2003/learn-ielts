import { Button } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import type { ComponentType, ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type {
  ExerciseKind,
  GrammarAnswer,
  GrammarAnswerValue,
  GrammarExercise,
} from "../../../api/grammar";
import { useSettings } from "../../../app/settings";
import { useExplainLanguages } from "../explain-lang";
import { OriginLabel } from "../labels";
import { localized } from "../text";
import { ChooseAnswer, GapKind, Reorder, SentenceKind } from "./kinds";
import type { KindProps } from "./kinds";
import { OwnSentence } from "./OwnSentence";
import { ReportDialog } from "./ReportDialog";

/** One component for each kind of exercise. */
export const EXERCISE_KINDS: Record<ExerciseKind, ComponentType<KindProps>> = {
  choose_answer: ChooseAnswer,
  fill_blank: GapKind,
  verb_form: GapKind,
  fix_error: SentenceKind,
  reorder: Reorder,
  combine: SentenceKind,
  rewrite: SentenceKind,
  own_sentence: OwnSentence,
};

export interface ExerciseViewProps {
  exercise: GrammarExercise;
  answer: GrammarAnswer | undefined;
  pending: boolean;
  /** A fixable message about the last answer. */
  error: string | null;
  onAnswer: (value: GrammarAnswerValue) => void;
  next?: { label: string; disabled?: boolean; onClick: () => void } | null;
  children?: ReactNode;
  /** Reporting needs a connection. */
  report?: boolean;
}

export function ExerciseView({
  exercise,
  answer,
  pending,
  error,
  onAnswer,
  next = null,
  children,
  report = true,
}: ExerciseViewProps) {
  const { t } = useTranslation("grammar");
  const { shortcuts } = useSettings();
  const languages = useExplainLanguages();
  const Kind = EXERCISE_KINDS[exercise.kind];
  const nextButton = useRef<HTMLButtonElement>(null);
  const hadAnswer = useRef(answer !== undefined);
  const answered = answer !== undefined;
  useEffect(() => {
    if (answered && !hadAnswer.current) {
      nextButton.current?.focus();
    }
    hadAnswer.current = answered;
  }, [answered]);

  return (
    <section className="grammar-exercise" aria-label={t("exercise.region")}>
      <div className="grammar-row">
        {localized(exercise.instruction, languages).map((line) => (
          <p key={line} className="grammar-instruction">
            {line}
          </p>
        ))}
        <OriginLabel origin={exercise.origin} />
      </div>
      <Kind
        exercise={exercise}
        locked={answered || pending}
        previous={answer?.value}
        shortcuts={shortcuts}
        submit={onAnswer}
      />
      <div aria-live="polite" className="grammar-result">
        {error === null ? null : <p className="grammar-error">{error}</p>}
        {answer === undefined ? null : (
          <Result answer={answer} kind={exercise.kind} languages={languages} />
        )}
      </div>
      {children}
      <div className="grammar-row">
        {next === null ? null : (
          <Button ref={nextButton} disabled={next.disabled === true} onClick={next.onClick}>
            {next.label}
          </Button>
        )}
        {report ? <ReportDialog exerciseId={exercise.exercise_id} /> : null}
      </div>
    </section>
  );
}

function Result({
  answer,
  kind,
  languages,
}: {
  answer: GrammarAnswer;
  kind: ExerciseKind;
  languages: ("vi" | "en")[];
}) {
  const { t } = useTranslation("grammar");
  return (
    <>
      {answer.correct === null ? null : (
        <p className={answer.correct ? "grammar-right" : "grammar-wrong"}>
          {t(answer.correct ? "exercise.correct" : "exercise.notQuite")}
        </p>
      )}
      {kind === "own_sentence" || answer.accepted.length === 0 ? null : (
        <p>{t("exercise.accepted", { answers: answer.accepted.join(" / ") })}</p>
      )}
      {answer.explanation === null
        ? null
        : localized(answer.explanation, languages).map((line) => <p key={line}>{line}</p>)}
    </>
  );
}
