import { Badge, EmptyState, LoadingState, PageHeading } from "@learn-ielts/ui";
import { useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { ApiError, NetworkError, NotDownloadedError } from "../../api/errors";
import type { GrammarAnswer, GrammarAnswerValue } from "../../api/grammar";
import type { SyncPackTopic } from "../../api/sync";
import { useSession } from "../../api/session";
import { uuidv7 } from "../../api/uuid";
import { APP_NAME } from "../../app/app-name";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { isCorrect } from "../offline/grade";
import { queueGrammarAnswer } from "../offline/queue";
import { examOpen, readPack } from "../offline/store";
import { syncNow } from "../offline/sync";
import { useStored } from "../offline/use-stored";
import { useExplainLanguages } from "./explain-lang";
import { ExerciseView } from "./exercises/ExerciseView";
import { ExamplesStep, RuleStep } from "./ReadingSteps";
import { titleOf } from "./text";

/** True when the server cannot be asked and nothing was loaded before. */
export const unreachable = (data: unknown, error: unknown, online: boolean): boolean =>
  data === undefined && (!online || error instanceof NetworkError);

export function useDownloadedGrammar() {
  const userId = useSession().data?.id ?? "";
  const stored = useStored(userId, async () => ({
    topics: (await readPack(userId))?.grammar ?? null,
    locked: await examOpen(userId),
  }));
  return { userId, stored };
}

function Gate({ children }: { children: (topics: SyncPackTopic[], userId: string) => ReactNode }) {
  const { t } = useTranslation("grammar");
  const online = useOnlineStatus();
  const { userId, stored } = useDownloadedGrammar();
  if (stored === undefined) {
    return <LoadingState label={t("loading")} retryLabel={t("retry")} />;
  }
  if (stored.topics === null) {
    return <QueryError error={online ? new NetworkError() : new NotDownloadedError()} />;
  }
  if (stored.locked) {
    return <QueryError error={new ApiError({ status: 409, code: "EXAM_IN_PROGRESS" })} />;
  }
  return children(stored.topics, userId);
}

/** The downloaded topics, for the Today and Topic map tabs. */
export function OfflineTopics() {
  const { t } = useTranslation("grammar");
  const languages = useExplainLanguages();
  return (
    <Gate>
      {(topics) => (
        <div className="grammar-stack">
          <h2>{t("downloaded.title")}</h2>
          {topics.length === 0 ? (
            <EmptyState message={t("downloaded.none")} />
          ) : (
            <ul className="grammar-list">
              {topics.map((topic) => (
                <li key={topic.topic_code} className="grammar-card grammar-row">
                  <Badge>{topic.topic_code}</Badge>
                  <Link to={`/grammar/lesson/${topic.topic_code}`}>
                    {titleOf(topic.lesson.title, languages)}
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </Gate>
  );
}

/** A downloaded topic: the lesson and every exercise, graded on this device. */
export function OfflineLesson({ topicCode }: { topicCode: string }) {
  const { t } = useTranslation("grammar");
  const languages = useExplainLanguages();
  const { stored } = useDownloadedGrammar();
  const topic =
    stored?.locked === false
      ? stored.topics?.find((item) => item.topic_code === topicCode)
      : undefined;
  const title =
    topic === undefined
      ? t("lesson.title", { code: topicCode })
      : titleOf(topic.lesson.title, languages);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  useEffect(() => {
    document.title = `${title} · ${APP_NAME}`;
  }, [title]);
  return (
    <>
      <PageHeading ref={heading} focusable>
        {title}
      </PageHeading>
      <Gate>
        {(topics, userId) => {
          const found = topics.find((item) => item.topic_code === topicCode);
          return found === undefined ? (
            <EmptyState
              message={t("downloaded.missing")}
              action={
                <Link className="ui-button ui-button--primary" to="/grammar/topics">
                  {t("lesson.toMap")}
                </Link>
              }
            />
          ) : (
            <Practice topic={found} userId={userId} />
          );
        }}
      </Gate>
    </>
  );
}

function Practice({ topic, userId }: { topic: SyncPackTopic; userId: string }) {
  const { t } = useTranslation("grammar");
  const api = useApi();
  // A sentence of their own needs the AI, which needs a connection.
  const exercises = topic.exercises.filter((item) => item.kind !== "own_sentence");
  const [index, setIndex] = useState(0);
  const [answers, setAnswers] = useState<Record<string, GrammarAnswer>>({});
  const [pending, setPending] = useState(false);
  const busy = useRef(false);
  const current = exercises[index];
  const answer = current === undefined ? undefined : answers[current.exercise_id];
  const last = index === exercises.length - 1;

  const grade = async (value: GrammarAnswerValue) => {
    if (current === undefined || busy.current) {
      return;
    }
    busy.current = true;
    setPending(true);
    try {
      // Stored before the result shows, so no graded answer is lost.
      await queueGrammarAnswer(userId, {
        topic: topic.topic_code,
        exerciseId: current.exercise_id,
        value,
      });
      setAnswers((held) => ({
        ...held,
        [current.exercise_id]: {
          answer_id: uuidv7(),
          exercise_id: current.exercise_id,
          value,
          correct: isCorrect(value, current.pieces, current.accepted),
          accepted: current.accepted,
          explanation: current.explanation,
          error_code: null,
          feedback: null,
          disputed: false,
        },
      }));
      void syncNow(api, userId);
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  return (
    <div className="grammar-stack">
      <h2>{t("step.examples")}</h2>
      <ExamplesStep lesson={topic.lesson} />
      <h2>{t("step.rule")}</h2>
      <RuleStep lesson={topic.lesson} />
      <h2>{t("step.practice")}</h2>
      {current === undefined ? (
        <p>{t("practice.none")}</p>
      ) : (
        <>
          <p className="grammar-muted">
            {t("practice.counter", { current: index + 1, total: exercises.length })}
          </p>
          <ExerciseView
            key={current.exercise_id}
            exercise={current}
            answer={answer}
            pending={pending}
            error={null}
            onAnswer={(value) => {
              void grade(value);
            }}
            next={
              last
                ? null
                : {
                    label: t("lesson.next"),
                    disabled: answer === undefined,
                    onClick: () => {
                      setIndex(index + 1);
                    },
                  }
            }
            report={false}
          />
          {last && answer !== undefined ? (
            <p>
              <Link to="/grammar/topics">{t("lesson.toMap")}</Link>
            </p>
          ) : null}
        </>
      )}
    </div>
  );
}
