import { Button, EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import type { GameItem, GameKind, ReviewInput, ReviewRating } from "../../api/vocabulary";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { systemClock } from "../import/review/audio-env";
import { ExamLocked } from "../vocab/ExamLocked";
import { FocusedHeading } from "../vocab/FocusedHeading";
import { appendReview, rerateReview } from "../vocab/outbox";
import { OutboxStatus } from "../vocab/OutboxStatus";
import { readVocabPrefs } from "../vocab/prefs";
import { isLocked, lockVocab, orLocked, vocabKeys } from "../vocab/query";
import { useExamCheck } from "../vocab/use-exam-check";
import { useFlushOnOpen, useOutbox } from "../vocab/use-outbox";
import { GAME_KINDS } from "./kinds";
import { buildBoards } from "./pairs";
import { PairsBoard } from "./PairsBoard";
import { GAMES } from "./registry";
import type { Game } from "./registry";
import type { GameAnswer } from "./types";
import "../vocab/vocab.css";

export const ROUND_SIZE = 8;
export const PAIRS_ROUND_SIZE = 12;

const SOUND_GAMES: readonly GameKind[] = ["catch_sound", "type_by_ear"];

interface RunnerProps {
  kind: GameKind;
  game: Game;
  items: GameItem[];
  onLocked: () => void;
  onAgain: () => void;
}

interface RoundEndProps {
  kind: GameKind;
  outbox: ReturnType<typeof useOutbox>;
  right: number;
  total: number;
  skipped: number;
  onAgain: () => void;
}

function RoundEnd({ kind, outbox, right, total, skipped, onAgain }: RoundEndProps) {
  const { t } = useTranslation("vocab");
  const nothingPlayed = total === 0;
  const bySound = SOUND_GAMES.includes(kind);
  return (
    <div className="vocab-stack">
      <OutboxStatus outbox={outbox} />
      <FocusedHeading>{t("round.end")}</FocusedHeading>
      {nothingPlayed ? (
        <Notice kind="error">{t(bySound ? "round.noSound" : "round.noPlayable")}</Notice>
      ) : (
        <>
          <p>{t("round.score", { right, total })}</p>
          {skipped === 0 ? null : (
            <p>{t(bySound ? "round.skipped" : "round.skippedOther", { count: skipped })}</p>
          )}
        </>
      )}
      <div className="vocab-row">
        <Button onClick={onAgain}>{t(nothingPlayed ? "round.newRound" : "round.again")}</Button>
        <Link className="vocab-tap" to="/vocabulary/today">
          {t("backToToday")}
        </Link>
      </div>
    </div>
  );
}

function Runner({ kind, game, items, onLocked, onAgain }: RunnerProps) {
  const { t } = useTranslation("vocab");
  const outbox = useOutbox();
  const { flush, userId } = outbox;
  useFlushOnOpen(flush);
  const [playable, setPlayable] = useState(() => items.filter((item) => game.canPlay(item)));
  const [index, setIndex] = useState(0);
  const [right, setRight] = useState(0);
  const { games, timer } = readVocabPrefs();
  useExamCheck(games, onLocked);
  const item = playable[index];

  const lastAnswer = useRef<ReviewInput | null>(null);

  const answer = useCallback(
    (result: GameAnswer) => {
      if (item === undefined) {
        return;
      }
      const op: ReviewInput = {
        op_id: uuidv7(),
        card_id: item.card_id,
        memory: item.memory,
        game: kind,
        rating: result.rating,
        elapsed_ms: result.elapsed_ms,
        reviewed_at: new Date(systemClock.now()).toISOString(),
      };
      appendReview(userId, op);
      lastAnswer.current = op;
      if (result.correct) {
        setRight((count) => count + 1);
      }
      void flush();
    },
    [item, userId, kind, flush],
  );
  const rerate = useCallback(
    (rating: ReviewRating) => {
      if (lastAnswer.current === null) {
        return;
      }
      lastAnswer.current = rerateReview(userId, lastAnswer.current, rating, systemClock.now());
      void flush();
    },
    [userId, flush],
  );
  const skip = useCallback(() => {
    setPlayable((current) => current.filter((other) => other !== item));
  }, [item]);
  const next = useCallback(() => {
    setIndex((current) => current + 1);
  }, []);

  if (item === undefined) {
    const skipped = items.length - playable.length;
    return (
      <RoundEnd
        kind={kind}
        outbox={outbox}
        right={right}
        total={playable.length}
        skipped={skipped}
        onAgain={onAgain}
      />
    );
  }
  return (
    <div className="vocab-stack">
      <p>{t("round.progress", { current: index + 1, total: playable.length })}</p>
      <game.Component
        key={item.card_id}
        data={item}
        timed={timer}
        nextDue={null}
        onAnswer={answer}
        onRerate={rerate}
        onUnplayable={skip}
        onNext={next}
      />
    </div>
  );
}

interface PairsRunnerProps {
  items: GameItem[];
  onLocked: () => void;
  onAgain: () => void;
}

function PairsRunner({ items, onLocked, onAgain }: PairsRunnerProps) {
  const { t } = useTranslation("vocab");
  const outbox = useOutbox();
  const { flush, userId } = outbox;
  useFlushOnOpen(flush);
  const [boards] = useState(() =>
    buildBoards(
      items.map((item) => ({
        key: item.card_id,
        headword: item.headword,
        synonyms: item.synonyms,
      })),
      Math.random,
    ),
  );
  const [index, setIndex] = useState(0);
  const [right, setRight] = useState(0);
  const { games } = readVocabPrefs();
  useExamCheck(games, onLocked);
  const board = boards[index];

  if (boards.length === 0) {
    return <NoPairs />;
  }
  if (board === undefined) {
    const total = boards.reduce((sum, played) => sum + played.pairs.length, 0);
    return (
      <RoundEnd
        kind="synonym_pairs"
        outbox={outbox}
        right={right}
        total={total}
        skipped={items.length - total}
        onAgain={onAgain}
      />
    );
  }
  const matched = (cardId: string, firstTry: boolean, elapsedMs: number) => {
    const item = items.find((other) => other.card_id === cardId);
    if (item === undefined) {
      return;
    }
    appendReview(userId, {
      op_id: uuidv7(),
      card_id: item.card_id,
      memory: item.memory,
      game: "synonym_pairs",
      rating: firstTry ? "good" : "again",
      elapsed_ms: elapsedMs,
      reviewed_at: new Date(systemClock.now()).toISOString(),
    });
    if (firstTry) {
      setRight((count) => count + 1);
    }
    void flush();
  };
  return (
    <div className="vocab-stack">
      <p>{t("games:pairs.board", { current: index + 1, total: boards.length })}</p>
      <PairsBoard
        key={index}
        board={board}
        onMatch={matched}
        onNext={() => {
          setIndex((current) => current + 1);
        }}
      />
    </div>
  );
}

function NoPairs() {
  const { t } = useTranslation("vocab");
  return (
    <EmptyState
      message={t("round.noPairs")}
      action={
        <Link className="vocab-tap" to="/vocabulary/today">
          {t("backToToday")}
        </Link>
      }
    />
  );
}

function Round({ kind }: { kind: GameKind }) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  // One key per round: a retry of the same round sends the same key.
  const [round, setRound] = useState(() => ({ n: 0, key: uuidv7() }));
  const queryKey = [...vocabKeys.all, "round", kind, round.n] as const;
  const game = GAMES[kind];
  const size = kind === "synonym_pairs" ? PAIRS_ROUND_SIZE : ROUND_SIZE;
  const query = useQuery({
    queryKey,
    queryFn: () => orLocked(api.startGameRound(kind, size, round.key)),
    gcTime: 0,
    staleTime: Infinity,
    refetchOnReconnect: false,
    refetchOnWindowFocus: false,
  });
  const retry = () => void query.refetch();
  if (query.data !== undefined && isLocked(query.data)) {
    return <ExamLocked />;
  }
  if (query.error instanceof ApiError && query.error.code === "NOT_ENOUGH_CARDS") {
    return (
      <EmptyState
        message={t(`round.tooFew.${kind}`)}
        action={
          <Link className="vocab-tap" to="/vocabulary/today">
            {t("backToToday")}
          </Link>
        }
      />
    );
  }
  if (query.data === undefined) {
    return query.isError ? (
      <QueryError error={query.error} onRetry={retry} />
    ) : (
      <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
    );
  }
  const locked = () => void lockVocab(queries);
  const again = () => {
    setRound((current) => ({ n: current.n + 1, key: uuidv7() }));
  };
  return game === undefined ? (
    <PairsRunner key={round.n} items={query.data.items} onLocked={locked} onAgain={again} />
  ) : (
    <Runner
      key={round.n}
      kind={kind}
      game={game}
      items={query.data.items}
      onLocked={locked}
      onAgain={again}
    />
  );
}

export function RoundPage() {
  const { t } = useTranslation("vocab");
  const { kind } = useParams();
  const known = GAME_KINDS.find((name) => name === kind);
  if (known === undefined) {
    return <NotFoundPage />;
  }
  return (
    <Page title={t(`play.${known}`)}>
      <Round key={known} kind={known} />
    </Page>
  );
}
