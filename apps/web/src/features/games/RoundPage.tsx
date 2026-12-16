import { Button, EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import type { GameItem, GameKind } from "../../api/vocabulary";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { systemClock } from "../import/review/audio-env";
import { ExamLocked } from "../vocab/ExamLocked";
import { FocusedHeading } from "../vocab/FocusedHeading";
import { appendReview } from "../vocab/outbox";
import { OutboxStatus } from "../vocab/OutboxStatus";
import { readVocabPrefs } from "../vocab/prefs";
import { isLocked, lockVocab, orLocked, vocabKeys } from "../vocab/query";
import { useExamCheck } from "../vocab/use-exam-check";
import { useFlushOnOpen, useOutbox } from "../vocab/use-outbox";
import { GAMES } from "./registry";
import type { Game } from "./registry";
import type { GameAnswer } from "./types";
import "../vocab/vocab.css";

export const ROUND_SIZE = 8;

interface RunnerProps {
  kind: GameKind;
  game: Game;
  items: GameItem[];
  onLocked: () => void;
  onAgain: () => void;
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

  const answer = useCallback(
    (result: GameAnswer) => {
      if (item === undefined) {
        return;
      }
      appendReview(userId, {
        op_id: uuidv7(),
        card_id: item.card_id,
        memory: item.memory,
        game: kind,
        rating: result.rating,
        elapsed_ms: result.elapsed_ms,
        reviewed_at: new Date(systemClock.now()).toISOString(),
      });
      if (result.correct) {
        setRight((count) => count + 1);
      }
      void flush();
    },
    [item, userId, kind, flush],
  );
  const skip = useCallback(() => {
    setPlayable((current) => current.filter((other) => other !== item));
  }, [item]);
  const next = useCallback(() => {
    setIndex((current) => current + 1);
  }, []);

  if (item === undefined) {
    const skipped = items.length - playable.length;
    const nothingPlayed = playable.length === 0;
    return (
      <div className="vocab-stack">
        <OutboxStatus outbox={outbox} />
        <FocusedHeading>{t("round.end")}</FocusedHeading>
        {nothingPlayed ? (
          <Notice kind="error">{t("round.noSound")}</Notice>
        ) : (
          <>
            <p>{t("round.score", { right, total: playable.length })}</p>
            {skipped === 0 ? null : <p>{t("round.skipped", { count: skipped })}</p>}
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
  return (
    <div className="vocab-stack">
      <p>{t("round.progress", { current: index + 1, total: playable.length })}</p>
      <game.Component
        key={item.card_id}
        data={item}
        timed={timer}
        nextDue={null}
        onAnswer={answer}
        onUnplayable={skip}
        onNext={next}
      />
    </div>
  );
}

function Round({ kind, game }: { kind: GameKind; game: Game }) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  // One key per round: a retry of the same round sends the same key.
  const [round, setRound] = useState(() => ({ n: 0, key: uuidv7() }));
  const queryKey = [...vocabKeys.all, "round", kind, round.n] as const;
  const query = useQuery({
    queryKey,
    queryFn: () => orLocked(api.startGameRound(kind, ROUND_SIZE, round.key)),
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
        message={t("round.tooFew")}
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
  return (
    <Runner
      key={round.n}
      kind={kind}
      game={game}
      items={query.data.items}
      onLocked={() => void lockVocab(queries)}
      onAgain={() => {
        setRound((current) => ({ n: current.n + 1, key: uuidv7() }));
      }}
    />
  );
}

export function RoundPage() {
  const { t } = useTranslation("vocab");
  const { kind } = useParams();
  const known = Object.keys(GAMES).find((name) => name === kind) as GameKind | undefined;
  const game = known === undefined ? undefined : GAMES[known];
  if (known === undefined || game === undefined) {
    return <NotFoundPage />;
  }
  return (
    <Page title={t("round.title")}>
      <Round kind={known} game={game} />
    </Page>
  );
}
