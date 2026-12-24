import { Button, LoadingState } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { uuidv7 } from "../../api/uuid";
import type { ReviewInput, ReviewItem, ReviewRating } from "../../api/vocabulary";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { GAMES } from "../games/registry";
import type { Game } from "../games/registry";
import { PairsBoard } from "../games/PairsBoard";
import type { GameAnswer, GameData } from "../games/types";
import { systemClock } from "../import/review/audio-env";
import { useCompleteDailyItem } from "../home/use-complete-item";
import { ExamLocked } from "./ExamLocked";
import { Flashcard, RATINGS } from "./Flashcard";
import { FocusedHeading } from "./FocusedHeading";
import { appendReview, memoryKey, queuedMemories, rerateReview } from "./outbox";
import { OutboxStatus } from "./OutboxStatus";
import { readVocabPrefs } from "./prefs";
import { isLocked, lockVocab, orLocked, vocabKeys } from "./query";
import { moveOn, rated, rerated, showPlain, startSession, takeBack } from "./session";
import type { SessionState, Turn } from "./session";
import { useExamCheck } from "./use-exam-check";
import { useFlushOnOnline, useOutbox } from "./use-outbox";
import "./vocab.css";

type Outbox = ReturnType<typeof useOutbox>;

const gameData = (item: ReviewItem): GameData => ({
  headword: item.face.headword,
  pos: item.face.pos,
  meaning: item.face.meaning,
  sentence: item.face.sentence,
  audio_uk_url: item.face.audio_uk_url,
  audio_us_url: item.face.audio_us_url,
  choices: item.choices,
  synonyms: item.synonyms,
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
  const complete = useCompleteDailyItem();
  useEffect(() => {
    void complete({ kind: "vocab_review" });
  }, [complete]);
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
  const [state, setState] = useState(() => startSession(items, Math.random));
  const { games, timer } = readVocabPrefs();
  useExamCheck(games, onLocked);
  const turn = state.turns[state.index];

  const send = useCallback(
    (current: Turn, rating: ReviewRating, elapsedMs: number, game: ReviewItem["game"]) => {
      const op: ReviewInput = {
        op_id: uuidv7(),
        card_id: current.item.card_id,
        memory: current.item.memory,
        game,
        rating,
        elapsed_ms: elapsedMs,
        reviewed_at: new Date(systemClock.now()).toISOString(),
      };
      appendReview(userId, op);
      void flush();
      return op;
    },
    [userId, flush],
  );

  const lastAnswer = useRef<ReviewInput | null>(null);

  const answer = useCallback(
    (result: GameAnswer) => {
      if (turn === undefined) {
        return;
      }
      const op = send(turn, result.rating, result.elapsed_ms, turn.item.game);
      lastAnswer.current = op;
      setState((current) => rated(current, turn, op.op_id, result.rating, false));
    },
    [turn, send],
  );
  const rerate = useCallback(
    (rating: ReviewRating) => {
      if (turn === undefined || lastAnswer.current === null) {
        return;
      }
      const op = rerateReview(userId, lastAnswer.current, rating, systemClock.now());
      lastAnswer.current = op;
      void flush();
      setState((current) => rerated(current, turn, op.op_id, rating));
    },
    [turn, userId, flush],
  );
  const next = useCallback(() => {
    setState((current) => moveOn(current, Math.random));
  }, []);
  const unplayable = useCallback(() => {
    if (turn !== undefined) {
      setState((current) => showPlain(current, turn.id));
    }
  }, [turn]);
  const matched = (turnId: number, firstTry: boolean, elapsedMs: number) => {
    const found = state.turns.find((other) => other.id === turnId);
    if (found === undefined) {
      return;
    }
    const rating: ReviewRating = firstTry ? "good" : "again";
    const { op_id: opId } = send(found, rating, elapsedMs, "synonym_pairs");
    setState((current) => rated(current, found, opId, rating, false));
  };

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
  const { board } = state;
  const game = state.plain.has(turn.id) ? undefined : gameOf(turn.item);
  const boardDone = state.done.filter((record) =>
    board?.pairs.some((pair) => pair.key === record.turn.id),
  ).length;
  // Cards are counted, so a board moves the number on with every word matched.
  const position =
    state.index + 1 + (board === null ? 0 : Math.min(boardDone, board.pairs.length - 1));
  return (
    <div className="vocab-stack">
      <p className="vocab-row">
        <span>{t("session.progress", { current: position, total: state.turns.length })}</span>
        {turn.item.is_new ? <strong>{t("session.new")}</strong> : null}
      </p>
      <OutboxStatus outbox={outbox} quiet />
      {board !== null ? (
        <PairsBoard
          key={board.pairs.map((pair) => pair.key).join()}
          board={board}
          onMatch={matched}
          onNext={next}
        />
      ) : game === undefined ? (
        <Flashcard
          key={turn.id}
          turn={turn}
          side={state.side}
          onFlip={() => {
            setState((current) => ({ ...current, side: "back" }));
          }}
          onRate={(rating, elapsedMs) => {
            const { op_id: opId } = send(turn, rating, elapsedMs, "flashcard");
            setState((current) => moveOn(rated(current, turn, opId, rating, true), Math.random));
          }}
        />
      ) : (
        <game.Component
          key={turn.id}
          data={gameData(turn.item)}
          timed={timer}
          nextDue={turn.repeat > 0 ? null : (turn.item.next_due ?? null)}
          onAnswer={answer}
          onRerate={rerate}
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
      {shortcuts && game === undefined && board === null ? (
        <p className="vocab-muted">{t("session.keys")}</p>
      ) : null}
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
