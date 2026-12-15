import { ErrorState } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { ApiError } from "../../api/errors";
import { QueryError } from "../../app/QueryError";

export type DiagnosisProblem = "NOT_GRADED" | "EXAM_IN_PROGRESS" | "NOT_A_WRONG_ANSWER" | "OTHER";

export function diagnosisProblem(error: unknown): DiagnosisProblem {
  if (error instanceof ApiError) {
    if (
      error.status === 409 &&
      (error.code === "NOT_GRADED" || error.code === "EXAM_IN_PROGRESS")
    ) {
      return error.code;
    }
    if (error.errors.some((entry) => entry.code === "NOT_A_WRONG_ANSWER")) {
      return "NOT_A_WRONG_ANSWER";
    }
  }
  return "OTHER";
}

export interface ProblemStateProps {
  error: unknown;
  attemptId: string;
  onRetry?: () => void;
}

/** Errors of the diagnosis calls: the known ones say what to do next, the rest use the shared state. */
export function ProblemState({ error, attemptId, onRetry }: ProblemStateProps) {
  const { t } = useTranslation("diagnosis");
  const problem = diagnosisProblem(error);
  if (problem === "OTHER") {
    return <QueryError error={error} {...(onRetry === undefined ? {} : { onRetry })} />;
  }
  const target = {
    NOT_GRADED: { to: `/attempts/${attemptId}/result`, label: t("problem.toResult") },
    EXAM_IN_PROGRESS: { to: "/library", label: t("problem.toExam") },
    NOT_A_WRONG_ANSWER: { to: `/attempts/${attemptId}/diagnosis`, label: t("problem.toQueue") },
  }[problem];
  return (
    <ErrorState kind="fixable" title={t(`problem.${problem}`)}>
      <Link to={target.to}>{target.label}</Link>
    </ErrorState>
  );
}
