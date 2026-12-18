import { EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../../api/context";
import type { GrammarSession, GrammarSessionMode } from "../../../api/grammar";
import { uuidv7 } from "../../../api/uuid";
import { Page } from "../../../app/Page";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { NotFoundPage } from "../../coming-soon/NotFoundPage";
import { RoundProgress, RoundSummary } from "../../games/GameFrame";
import { ExerciseView } from "../exercises/ExerciseView";
import { grammarKeys, hasCode, isNotFound } from "../query";
import { useAnswer } from "../use-answer";
import { useSessionCache } from "../use-session-cache";
import "../grammar.css";

export const GAMES = {
  "fix-error": { mode: "game_fix_error", other: "build-sentence" },
  "build-sentence": { mode: "game_reorder", other: "fix-error" },
} as const;
export type GameSlug = keyof typeof GAMES;

const TOPIC_CODE = /^GR-\d-\d{2}$/;
const KEYS: Record<GameSlug, string> = {
  "fix-error": "fixError",
  "build-sentence": "buildSentence",
};

export function GrammarGamePage() {
  const { game = "", topicCode = "" } = useParams();
  if (!(game in GAMES) || !TOPIC_CODE.test(topicCode)) {
    return <NotFoundPage />;
  }
  return <Round key={`${game}:${topicCode}`} slug={game as GameSlug} topicCode={topicCode} />;
}

function Round({ slug, topicCode }: { slug: GameSlug; topicCode: string }) {
  const { t } = useTranslation("grammar");
  const [round, setRound] = useState(() => ({ n: 0, key: uuidv7() }));
  return (
    <Page title={t(`game.${KEYS[slug]}`)}>
      <Started
        key={round.n}
        slug={slug}
        topicCode={topicCode}
        startKey={round.key}
        onAgain={() => {
          setRound((now) => ({ n: now.n + 1, key: uuidv7() }));
        }}
      />
    </Page>
  );
}

interface StartedProps {
  slug: GameSlug;
  topicCode: string;
  startKey: string;
  onAgain: () => void;
}

function Started({ slug, topicCode, startKey, onAgain }: StartedProps) {
  const { t } = useTranslation("grammar");
  const api = useApi();
  const queries = useQueryClient();
  const online = useOnlineStatus();
  const mode: GrammarSessionMode = GAMES[slug].mode;
  const key = grammarKeys.session(mode, topicCode);
  const session = useQuery({
    queryKey: key,
    queryFn: () => api.startGrammarSession({ topic_code: topicCode, mode }, startKey),
    enabled: online,
    staleTime: Infinity,
    gcTime: 0,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: false,
  });
  const lessonLink = (
    <Link className="ui-button ui-button--secondary" to={`/grammar/lesson/${topicCode}`}>
      {t("game.toLesson")}
    </Link>
  );
  if (session.data === undefined) {
    if (!online) {
      return <Notice kind="warning">{t("game.offline")}</Notice>;
    }
    if (hasCode(session.error, "NOT_ENOUGH_EXERCISES")) {
      return <EmptyState message={t("game.notEnough")} action={lessonLink} />;
    }
    if (isNotFound(session.error)) {
      return (
        <EmptyState
          message={t("lesson.preparing")}
          action={
            <Link className="ui-button ui-button--primary" to="/grammar/topics">
              {t("lesson.toMap")}
            </Link>
          }
        />
      );
    }
    return session.isError ? (
      <QueryError
        error={session.error}
        onRetry={() => {
          void session.refetch();
        }}
      />
    ) : (
      <LoadingState label={t("loading")} retryLabel={t("retry")} />
    );
  }
  return (
    <Play
      slug={slug}
      topicCode={topicCode}
      session={session.data}
      onAgain={() => {
        queries.removeQueries({ queryKey: key });
        onAgain();
      }}
    />
  );
}

interface PlayProps {
  slug: GameSlug;
  topicCode: string;
  session: GrammarSession;
  onAgain: () => void;
}

function Play({ slug, topicCode, session, onAgain }: PlayProps) {
  const { t } = useTranslation("grammar");
  const api = useApi();
  const cache = useSessionCache(GAMES[slug].mode, topicCode);
  const answers = useAnswer(session, cache);
  const exercises = session.exercises;
  const answered = new Map(session.answers.map((item) => [item.exercise_id, item]));
  const firstOpen = exercises.findIndex((item) => !answered.has(item.exercise_id));
  const [index, setIndex] = useState(firstOpen < 0 ? Math.max(exercises.length - 1, 0) : firstOpen);
  const [finishing, setFinishing] = useState(false);
  const [failure, setFailure] = useState<unknown>(null);
  const [done, setDone] = useState(session.state === "finished");
  const finishKey = useRef(uuidv7());

  const finish = async () => {
    if (finishing) {
      return;
    }
    setFinishing(true);
    setFailure(null);
    try {
      cache.replace(
        await api.updateGrammarSession(session.session_id, { finished: true }, finishKey.current),
      );
      setDone(true);
    } catch (error) {
      if (hasCode(error, "SESSION_FINISHED")) {
        await cache.reload(session.session_id).catch(() => undefined);
        setDone(true);
      } else {
        setFailure(error);
      }
    } finally {
      setFinishing(false);
    }
  };

  if (done) {
    const right =
      session.summary?.correct ?? session.answers.filter((item) => item.correct === true).length;
    const total = exercises.length;
    return (
      <RoundSummary
        heading={t("game.end")}
        again={{ label: t("game.again"), onClick: onAgain }}
        back={{ label: t("game.backToTopics"), to: "/grammar/topics" }}
        links={
          <Link className="vocab-tap" to={`/grammar/play/${GAMES[slug].other}/${topicCode}`}>
            {t(`game.other.${KEYS[GAMES[slug].other]}`)}
          </Link>
        }
      >
        <p>{t("game.score", { right, total })}</p>
      </RoundSummary>
    );
  }
  const current = exercises[index];
  if (current === undefined) {
    return <EmptyState message={t("practice.none")} />;
  }
  const answer = answered.get(current.exercise_id);
  const last = index === exercises.length - 1;
  return (
    <div className="vocab-stack">
      <RoundProgress text={t("game.progress", { current: index + 1, total: exercises.length })} />
      {answers.notice === null ? null : <Notice kind="info">{answers.notice}</Notice>}
      <ExerciseView
        key={current.exercise_id}
        exercise={current}
        answer={answer}
        pending={answers.pending.includes(current.exercise_id)}
        error={answers.errors[current.exercise_id] ?? null}
        onAnswer={(value) => {
          void answers.answer(current, value);
        }}
        next={{
          label: last ? t("game.result") : t("lesson.next"),
          disabled: answer === undefined || finishing,
          onClick: () => {
            if (last) {
              void finish();
            } else {
              setIndex(index + 1);
            }
          },
        }}
      />
      {failure === null ? null : (
        <QueryError
          error={failure}
          onRetry={() => {
            void finish();
          }}
        />
      )}
    </div>
  );
}
