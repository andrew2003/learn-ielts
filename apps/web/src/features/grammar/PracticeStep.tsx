import { EmptyState, Button } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { GrammarSession } from "../../api/grammar";
import { ExerciseView } from "./exercises/ExerciseView";
import type { useAnswer } from "./use-answer";

export interface PracticeStepProps {
  session: GrammarSession;
  answers: ReturnType<typeof useAnswer>;
  onDone: () => void;
  disabled: boolean;
}

/** One exercise at a time; the step is left only when every exercise has an answer. */
export function PracticeStep({ session, answers, onDone, disabled }: PracticeStepProps) {
  const { t } = useTranslation("grammar");
  const exercises = session.exercises.filter((item) => item.kind !== "own_sentence");
  const answered = new Map(session.answers.map((item) => [item.exercise_id, item]));
  const firstOpen = exercises.findIndex((item) => !answered.has(item.exercise_id));
  const [index, setIndex] = useState(firstOpen < 0 ? Math.max(exercises.length - 1, 0) : firstOpen);
  const current = exercises[index];
  if (current === undefined) {
    return (
      <EmptyState
        message={t("practice.none")}
        action={<Button onClick={onDone}>{t("lesson.next")}</Button>}
      />
    );
  }
  const answer = answered.get(current.exercise_id);
  const last = index === exercises.length - 1;
  return (
    <div className="grammar-stack">
      <p className="grammar-muted">
        {t("practice.counter", { current: index + 1, total: exercises.length })}
      </p>
      <ExerciseView
        key={current.exercise_id}
        exercise={current}
        answer={answer}
        pending={answers.pending.includes(current.exercise_id)}
        error={answers.errors[current.exercise_id] ?? null}
        onAnswer={(value) => {
          if (!disabled) {
            void answers.answer(current, value);
          }
        }}
        next={{
          label: t("lesson.next"),
          disabled: answer === undefined || (last && disabled),
          onClick: () => {
            if (last) {
              onDone();
            } else {
              setIndex(index + 1);
            }
          },
        }}
      />
    </div>
  );
}
