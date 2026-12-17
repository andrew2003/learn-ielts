import { Button, CheckboxField, Dialog, LoadingState, TextField } from "@learn-ielts/ui";
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../api/context";
import { QueryError } from "../../app/QueryError";
import { deckError } from "./deck-errors";
import type { DeckError } from "./deck-errors";
import { isLocked, lockVocab, orLocked, vocabKeys } from "./query";

const PAGE_SIZE = 20;
const SEARCH_DELAY_MS = 300;

interface AddToDeckDialogProps {
  onAdd: (cardIds: string[]) => Promise<void>;
  onClose: () => void;
}

/** Picks cards of "My words" for a deck. */
export function AddToDeckDialog({ onAdd, onClose }: AddToDeckDialogProps) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  const [text, setText] = useState("");
  const [q, setQ] = useState("");
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<DeckError | null>(null);

  useEffect(() => {
    const timer = setTimeout(() => {
      setQ(text.trim());
    }, SEARCH_DELAY_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [text]);

  const query = useInfiniteQuery({
    queryKey: [...vocabKeys.cards, "picker", q],
    queryFn: ({ pageParam }) =>
      orLocked(api.listCards({ limit: PAGE_SIZE, ...(q === "" ? {} : { q }) }, pageParam)),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => (isLocked(page) || !page.has_more ? null : page.next_cursor),
    gcTime: 0,
  });
  const pages = query.data?.pages ?? [];
  const locked = pages.some(isLocked);
  useEffect(() => {
    // The deck behind this dialog holds meanings too.
    if (locked) {
      void lockVocab(queries);
    }
  }, [locked, queries]);
  const cards = pages.flatMap((page) => (isLocked(page) ? [] : page.items));
  const retry = () => void query.refetch();

  const add = async () => {
    setBusy(true);
    setFailure(null);
    try {
      await onAdd([...chosen]);
      onClose();
    } catch (error) {
      setFailure(deckError(error));
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
      title={t("decks.addFromWords")}
      description={t("decks.pickText")}
      closeLabel={t("close")}
    >
      <div className="vocab-stack">
        <TextField
          label={t("list.search")}
          type="search"
          value={text}
          maxLength={100}
          onChange={(event) => {
            setText(event.target.value);
          }}
        />
        {query.data === undefined ? (
          query.isError ? (
            <QueryError error={query.error} onRetry={retry} />
          ) : (
            <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
          )
        ) : cards.length === 0 ? (
          <p>{t(q === "" ? "list.empty" : "list.noMatch")}</p>
        ) : (
          <ul className="vocab-list">
            {cards.map((card) => (
              <li key={card.id}>
                <CheckboxField
                  label={card.headword}
                  checked={chosen.has(card.id)}
                  onChange={(event) => {
                    const next = new Set(chosen);
                    if (event.target.checked) {
                      next.add(card.id);
                    } else {
                      next.delete(card.id);
                    }
                    setChosen(next);
                  }}
                />
              </li>
            ))}
          </ul>
        )}
        {query.data !== undefined && query.isError ? (
          <QueryError error={query.error} onRetry={retry} />
        ) : null}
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
        {failure === null ? null : <p role="alert">{t(`decks.error.${failure}`)}</p>}
        <div>
          <Button loading={busy} disabled={chosen.size === 0} onClick={() => void add()}>
            {t("decks.addChosen", { count: chosen.size })}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
