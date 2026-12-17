import { Badge, Button, EmptyState, LoadingState } from "@learn-ielts/ui";
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import type { DeckSummary } from "../../api/vocabulary";
import { QueryError } from "../../app/QueryError";
import { DeckFormDialog } from "./DeckFormDialog";
import { ExamLocked } from "./ExamLocked";
import { intentKeys } from "./intent";
import { isLocked, orLocked, vocabKeys } from "./query";

export const DECK_PAGE_SIZE = 20;

function Row({ deck }: { deck: DeckSummary }) {
  const { t } = useTranslation("vocab");
  return (
    <li className="vocab-card">
      <p className="vocab-row">
        <Link className="vocab-tap" to={`/vocabulary/decks/${deck.id}`}>
          {deck.title}
        </Link>
        <Badge>{t(`decks.kind.${deck.kind}`)}</Badge>
        {deck.kind === "user" ? <span>{t(`decks.visible.${deck.visibility}`)}</span> : null}
      </p>
      <p className="vocab-muted">
        {t("decks.counts", { words: deck.word_count, mine: deck.in_my_cards_count })}
      </p>
    </li>
  );
}

export function DecksTab() {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  const [creating, setCreating] = useState(false);
  const [write] = useState(intentKeys);
  const query = useInfiniteQuery({
    queryKey: vocabKeys.decks,
    queryFn: ({ pageParam }) => orLocked(api.listDecks(DECK_PAGE_SIZE, pageParam)),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => (isLocked(page) || !page.has_more ? null : page.next_cursor),
    gcTime: 0,
  });
  const pages = query.data?.pages ?? [];
  if (pages.some(isLocked)) {
    return <ExamLocked />;
  }
  const decks = pages.flatMap((page) => (isLocked(page) ? [] : page.items));
  const retry = () => void query.refetch();
  const newButton = (
    <Button
      onClick={() => {
        setCreating(true);
      }}
    >
      {t("decks.new")}
    </Button>
  );
  return (
    <div className="vocab-stack">
      {query.data === undefined ? (
        query.isError ? (
          <QueryError error={query.error} onRetry={retry} />
        ) : (
          <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
        )
      ) : decks.length === 0 ? (
        <EmptyState
          message={t("decks.empty")}
          action={
            <div className="vocab-row">
              {newButton}
              <Link className="vocab-tap" to="/vocabulary/words">
                {t("decks.addWords")}
              </Link>
            </div>
          }
        />
      ) : (
        <>
          <div>{newButton}</div>
          <ul className="vocab-list" aria-label={t("tab.decks")}>
            {decks.map((deck) => (
              <Row key={deck.id} deck={deck} />
            ))}
          </ul>
          {query.isError ? <QueryError error={query.error} onRetry={retry} /> : null}
          {query.hasNextPage ? (
            <div>
              <Button
                variant="secondary"
                loading={query.isFetchingNextPage}
                onClick={() => void query.fetchNextPage()}
              >
                {t("list.more")}
              </Button>
            </div>
          ) : null}
        </>
      )}
      {creating ? (
        <DeckFormDialog
          title={t("decks.new")}
          description={t("decks.newText")}
          submitLabel={t("decks.create")}
          initial={{ title: "", visibility: "private" }}
          onSubmit={async (fields) => {
            await write(fields, (key) => api.createDeck(fields, key));
            await queries.invalidateQueries({ queryKey: vocabKeys.decks });
          }}
          onClose={() => {
            setCreating(false);
          }}
        />
      ) : null}
    </div>
  );
}
