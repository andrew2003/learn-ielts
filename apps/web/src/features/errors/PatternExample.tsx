import { Button } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { ErrorInstance } from "../../api/learning";
import { formatDate } from "../import/format";
import { useMe } from "./use-me";
import type { usePatternExample } from "./use-pattern-example";

export const joinGiven = (value: string | string[]): string =>
  Array.isArray(value) ? value.join(", ") : value;

/** What the learner wrote and the answer: shown only when the server did not lock it. */
export function AnswerLine({ instance }: { instance: ErrorInstance }) {
  const { t } = useTranslation("errors");
  if (instance.answers_locked) {
    return <p>{t("answersLocked")}</p>;
  }
  if (instance.given === undefined || instance.correct === undefined) {
    return null;
  }
  return (
    <p>
      {t("youWrote", { given: joinGiven(instance.given), correct: instance.correct.join(" / ") })}
    </p>
  );
}

export function PatternExample({ example }: { example: ReturnType<typeof usePatternExample> }) {
  const { t, i18n } = useTranslation("errors");
  const me = useMe();
  if (example.isPending) {
    return <p role="status">{t("example.loading")}</p>;
  }
  if (example.isError) {
    return (
      <p role="alert" className="error-example__failed">
        {t("example.failed")}{" "}
        <Button
          variant="secondary"
          onClick={() => {
            void example.refetch();
          }}
        >
          {t("retry")}
        </Button>
      </p>
    );
  }
  const instance = example.data;
  if (instance === null) {
    return null;
  }
  return (
    <div className="error-example">
      <p>
        {instance.part === null
          ? t("example.question", { number: instance.question_number })
          : t("example.questionPart", { number: instance.question_number, part: instance.part })}
        {" · "}
        {formatDate(instance.occurred_at, i18n.language, me?.tz)}
      </p>
      <AnswerLine instance={instance} />
    </div>
  );
}
