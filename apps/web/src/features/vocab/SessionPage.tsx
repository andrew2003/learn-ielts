import { Button, LoadingState } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { uuidv7 } from "../../api/uuid";
import type { ReviewItem, ReviewRating } from "../../api/vocabulary";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { GAMES } from "../games/registry";
import type { Game } from "../games/registry";
import type { GameAnswer, GameData } from "../games/types";
import { systemClock } from "../import/review/audio-env";
import { ExamLocked } from "./ExamLocked";
import { Flashcard, RATINGS } from "./Flashcard";
import { FocusedHeading } from "./FocusedHeading";
import { appendReview, memoryKey, queuedMemories } from "./outbox";
import { OutboxStatus } from "./OutboxStatus";
import { readVocabPrefs } from "./prefs";
import { isLocked, lockVocab, orLocked, vocabKeys } from "./query";
import { moveOn, rated, startSession, takeBack } from "./session";
import type { SessionState, Turn } from "./session";
import { useExamCheck } from "./use-exam-check";
import { useFlushOnOnline, useOutbox } from "./use-outbox";
import "./vocab.css";

type Outbox = ReturnType<typeof useOutbox>;

const gameData = (item: ReviewItem): GameData => ({
  headword: item.face.headword,
  meaning: item.face.meaning,
  audio_uk_url: item.face.audio_uk_url,
  audio_us_url: item.face.audio_us_url,
  choices: item.choices,
});

/** The game of a turn, or none when it is shown as a flashcard. */
function gameOf(item: ReviewItem): Game | undefined {
  if (item.game === "flashcard") {
    return undefined;
  }
  const game = GAMES[item.game];
  return game?.canPlay(gameData(item)) === true ? game : undefined;
}

const notWaiting = (items: ReviewItem[], userId: string): ReviewItem[] => {
  const waiting = queuedMemories(userId);
  return items.filter((item) => !waiting.has(memoryKey(item.card_id, item.memory)));
};

interface EndProps {
  run: number;
  state: SessionState;
  outbox: Outbox;
  onContinue: () => void;
  onUndo: () => void;
  onLocked: () => void;
}

function SessionEnd({ run, state, outbox, onContinue, onUndo, onLocked }: EndProps) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const { flush, userId } = outbox;
  const { games } = readVocabPrefs();
  const left = useQuery({
    queryKey: [...vocabKeys.all, "left", run, state.done.length],
    queryFn: async () => {
      await flush();
      const queue = await orLocked(api.getReviewQueue(games));
      if (isLocked(queue)) {
        onLocked();
        return 0;
      }
      return notWaiting(queue.items, userId).length;
    },
    gcTime: 0,
    refetchOnWindowFocus: false,
  });
  const cards = new Set(
    state.done.map(({ turn }) => memoryKey(turn.item.card_id, turn.item.memory)),
  );
  return (
    <div className="vocab-stack">
      <FocusedHeading>{t("end.title")}</FocusedHeading>
      <p>{t("end.reviewed", { count: cards.size })}</p>
      <ul aria-label={t("end.ratings")}>
        {RATINGS.map((rating) => (
          <li key={rating}>
            {t("end.ratingCount", {
              rating: t(`rating.${rating}`),
              count: state.done.filter((record) => record.rating === rating).length,
            })}
          </li>
        ))}
      </ul>
      <OutboxStatus outbox={outbox} />
      {state.undo === null ? null : (
        <div>
          <Button variant="secondary" onClick={onUndo}>
            {t("session.undo")}
          </Button>
        </div>
      )}
      {left.isPending ? (
        <p role="status">{t("end.checking")}</p>
      ) : left.isError ? (
        <QueryError error={left.error} onRetry={() => void left.refetch()} />
      ) : left.data > 0 ? (
        <div className="vocab-row">
          <p>{t("end.more")}</p>
          <Button onClick={onContinue}>{t("end.continue")}</Button>
        </div>
      ) : (
        <p role="status">{t("end.done")}</p>
      )}
      <p className="vocab-row">
        <Link className="vocab-tap" to="/vocabulary/today">
          {t("backToToday")}
        </Link>
        <Link className="vocab-tap" to="/vocabulary/words">
          {t("toWords")}
        </Link>
      </p>
    </div>
  );
}

interface RunnerProps {
  run: number;
  items: ReviewItem[];
  onContinue: () => void;
  onLocked: () => void;
}

function Runner({ run, items, onContinue, onLocked }: RunnerProps) {
  const { t } = useTranslation("vocab");
  const { shortcuts } = useSettings();
  const outbox = useOutbox();
  const { flush, userId } = outbox;
  useFlushOnOnline(flush);
  const [state, setState] = useState(() => startSession(items));
  const [plain, setPlain] = useState<ReadonlySet<number>>(new Set());
  const { games, timer } = readVocabPrefs();
  useExamCheck(games, onLocked);
  const turn = state.turns[state.index];

  const send = useCallback(
    (current: Turn, rating: ReviewRating, elapsedMs: number, game: ReviewItem["game"]) => {
      const opId = uuidv7();
      appendReview(userId, {
        op_id: opId,
        card_id: current.item.card_id,
        memory: current.item.memory,
        game,
        rating,
        elapsed_ms: elapsedMs,
        reviewed_at: new Date(systemClock.now()).toISOString(),
      });
      void flush();
      return opId;
    },
    [userId, flush],
  );

  const answer = useCallback(
    (result: GameAnswer) => {
      if (turn === undefined) {
        return;
      }
      const opId = send(turn, result.rating, result.elapsed_ms, turn.item.game);
      setState((current) => rated(current, turn, opId, result.rating, false));
    },
    [turn, send],
  );
  const next = useCallback(() => {
    setState(moveOn);
  }, []);
  const unplayable = useCallback(() => {
    if (turn !== undefined) {
      setPlain((current) => new Set([...current, turn.id]));
    }
  }, [turn]);

  const undo = () => {
    const last = state.undo;
    if (last === null) {
      return;
    }
    appendReview(userId, {
      op_id: uuidv7(),
      undo_op_id: last.opId,
      reviewed_at: new Date(systemClock.now()).toISOString(),
    });
    void flush();
    setState(takeBack);
  };

  if (turn === undefined) {
    return (
      <SessionEnd
        run={run}
        state={state}
        outbox={outbox}
        onContinue={onContinue}
        onUndo={undo}
        onLocked={onLocked}
      />
    );
  }
  const game = plain.has(turn.id) ? undefined : gameOf(turn.item);
  return (
    <div className="vocab-stack">
      <p className="vocab-row">
        <span>
          {t("session.progress", { current: state.index + 1, total: state.turns.length })}
        </span>
        {turn.item.is_new ? <strong>{t("session.new")}</strong> : null}
      </p>
      <OutboxStatus outbox={outbox} quiet />
      {game === undefined ? (
        <Flashcard
          key={turn.id}
          turn={turn}
          side={state.side}
          onFlip={() => {
            setState((current) => ({ ...current, side: "back" }));
          }}
          onRate={(rating, elapsedMs) => {
            const opId = send(turn, rating, elapsedMs, "flashcard");
            setState((current) => moveOn(rated(current, turn, opId, rating, true)));
          }}
        />
      ) : (
        <game.Component
          key={turn.id}
          data={gameData(turn.item)}
          timed={timer}
          nextDue={turn.repeat > 0 ? null : turn.item.next_due}
          onAnswer={answer}
          onUnplayable={unplayable}
          onNext={next}
        />
      )}
      {state.undo === null ? null : (
        <div>
          <Button variant="secondary" onClick={undo}>
            {t("session.undo")}
          </Button>
        </div>
      )}
      {shortcuts && game === undefined ? <p className="vocab-muted">{t("session.keys")}</p> : null}
    </div>
  );
}

export function SessionPage() {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  const { flush, userId } = useOutbox();
  const [run, setRun] = useState(0);
  const { games } = readVocabPrefs();
  const queryKey = [...vocabKeys.all, "session", run] as const;
  // Loaded once: the queue never replaces a running session.
  const query = useQuery({
    queryKey,
    queryFn: async () => {
      await flush();
      const queue = await orLocked(api.getReviewQueue(games));
      return isLocked(queue) ? queue : notWaiting(queue.items, userId);
    },
    gcTime: 0,
    staleTime: Infinity,
    refetchOnReconnect: false,
    refetchOnWindowFocus: false,
  });
  const retry = () => void query.refetch();
  return (
    <Page title={t("session.title")}>
      {query.data === undefined ? (
        query.isError ? (
          <QueryError error={query.error} onRetry={retry} />
        ) : (
          <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
        )
      ) : isLocked(query.data) ? (
        <ExamLocked />
      ) : (
        <Runner
          key={run}
          run={run}
          items={query.data}
          onContinue={() => {
            setRun((current) => current + 1);
          }}
          onLocked={() => void lockVocab(queries)}
        />
      )}
    </Page>
  );
}
