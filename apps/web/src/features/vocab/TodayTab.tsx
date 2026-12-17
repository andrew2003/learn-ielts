import { Button, CheckboxField, EmptyState, LoadingState } from "@learn-ielts/ui";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import type { ReviewQueue } from "../../api/vocabulary";
import { QueryError } from "../../app/QueryError";
import { GAME_KINDS } from "../games/kinds";
import { AddWordDialog } from "./AddWordDialog";
import { ExamLocked } from "./ExamLocked";
import { memoryKey } from "./outbox";
import { OutboxStatus } from "./OutboxStatus";
import { useVocabPrefs } from "./prefs";
import { isLocked, orLocked, vocabKeys } from "./query";
import { useFlushOnOpen, useOutbox } from "./use-outbox";

/** The counts without the cards whose review still waits on this device. */
function countLeft(queue: ReviewQueue, hidden: Set<string>): number {
  const waiting = queue.items.filter((item) =>
    hidden.has(memoryKey(item.card_id, item.memory)),
  ).length;
  return Math.max(queue.due_count + queue.new_count - waiting, 0);
}

export function TodayTab() {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const outbox = useOutbox();
  useFlushOnOpen(outbox.flush);
  const { prefs, update } = useVocabPrefs();
  const [adding, setAdding] = useState(false);
  const query = useQuery({
    queryKey: vocabKeys.queue(prefs.games),
    queryFn: () => orLocked(api.getReviewQueue(prefs.games)),
    gcTime: 0,
    placeholderData: keepPreviousData,
  });
  if (query.data !== undefined && isLocked(query.data)) {
    return <ExamLocked />;
  }
  const retry = () => void query.refetch();
  if (query.data === undefined) {
    return query.isError ? (
      <QueryError error={query.error} onRetry={retry} />
    ) : (
      <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
    );
  }
  const queue = query.data;
  const count = countLeft(queue, outbox.hidden);
  return (
    <div className="vocab-stack">
      <OutboxStatus outbox={outbox} />
      {count === 0 ? (
        <EmptyState
          message={t("today.empty")}
          action={
            <Button
              onClick={() => {
                setAdding(true);
              }}
            >
              {t("add.button")}
            </Button>
          }
        />
      ) : (
        <>
          <p className="vocab-big">{t("today.cards", { count })}</p>
          <p>{t("today.minutes", { count: queue.estimated_minutes })}</p>
          {queue.spread_days > 0 ? <p>{t("today.spread", { count: queue.spread_days })}</p> : null}
          <CheckboxField
            label={t("today.games")}
            checked={prefs.games}
            onChange={(event) => {
              update({ games: event.target.checked });
            }}
          />
          <CheckboxField
            label={t("today.timer")}
            checked={prefs.timer}
            onChange={(event) => {
              update({ timer: event.target.checked });
            }}
          />
          <div className="vocab-row">
            <Link className="ui-button ui-button--primary" to="/vocabulary/review">
              {t("today.start")}
            </Link>
          </div>
          <h2>{t("today.play")}</h2>
          <ul className="vocab-row vocab-games">
            {GAME_KINDS.map((kind) => (
              <li key={kind}>
                <Link className="ui-button ui-button--secondary" to={`/vocabulary/play/${kind}`}>
                  {t(`play.${kind}`)}
                </Link>
              </li>
            ))}
          </ul>
        </>
      )}
      <AddWordDialog open={adding} onOpenChange={setAdding} />
    </div>
  );
}
