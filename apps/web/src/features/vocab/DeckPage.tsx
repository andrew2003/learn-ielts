import {
  Badge,
  Button,
  CheckboxField,
  ConfirmDialog,
  EmptyState,
  LoadingState,
  Notice,
} from "@learn-ielts/ui";
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams } from "react-router";

import { useApi } from "../../api/context";
import type { DeckItem, DeckSummary, UpdateDeckRequest } from "../../api/vocabulary";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { AddToDeckDialog } from "./AddToDeckDialog";
import { deckError, isDeckGone, isSystemDeck } from "./deck-errors";
import type { DeckError } from "./deck-errors";
import { DeckFormDialog } from "./DeckFormDialog";
import { ExamLocked } from "./ExamLocked";
import { intentKeys } from "./intent";
import { isExamError, isLocked, lockVocab, orLocked, vocabKeys } from "./query";
import { readVocabPrefs } from "./prefs";
import { meaningOf, posKey } from "./text";
import { useExamCheck } from "./use-exam-check";
import "./vocab.css";

const ITEM_PAGE_SIZE = 50;

function Item({
  item,
  chosen,
  onChoose,
}: {
  item: DeckItem;
  chosen: boolean;
  onChoose: (chosen: boolean) => void;
}) {
  const { t } = useTranslation("vocab");
  const { language } = useSettings();
  return (
    <li className="vocab-card">
      <CheckboxField
        label={item.headword}
        checked={chosen}
        onChange={(event) => {
          onChoose(event.target.checked);
        }}
      />
      <p className="vocab-row">
        {item.pos === null ? null : <em>{t(posKey(item.pos))}</em>}
        <span>{meaningOf(item.meaning, language)?.text ?? t("noMeaning")}</span>
        {item.card_id === null ? null : (
          <Link className="vocab-tap" to={`/vocabulary/words/${item.card_id}`}>
            {t("decks.inMyCardsOf", { word: item.headword })}
          </Link>
        )}
      </p>
    </li>
  );
}

interface DeckViewProps {
  deck: DeckSummary;
  items: DeckItem[];
  more: { has: boolean; busy: boolean; load: () => void; error: Error | null; retry: () => void };
}

type Running = "all" | "selected" | "remove" | "delete";

/** What the last action came to, said in one line. */
type Outcome =
  | { kind: "added"; added: number; had: number }
  | { kind: "removed"; count: number }
  | { kind: "failed"; error: DeckError };

function DeckView({ deck, items, more }: DeckViewProps) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  const navigate = useNavigate();
  const [write] = useState(intentKeys);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [dialog, setDialog] = useState<"edit" | "delete" | "pick" | null>(null);
  const [running, setRunning] = useState<Running | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const started = useRef(false);
  const line = useRef<HTMLParagraphElement>(null);
  // The button just used is often disabled or gone, so the focus goes to what it did.
  useEffect(() => {
    line.current?.focus();
  }, [outcome]);
  const own = deck.kind === "user";
  const picked = items.filter((item) => chosen.has(item.item_id)).map((item) => item.item_id);
  const close = () => {
    setDialog(null);
  };
  const reload = () => queries.invalidateQueries({ queryKey: vocabKeys.all });

  /** A write was refused: what the server no longer has is read again. */
  const settle = async (error: unknown) => {
    if (isExamError(error)) {
      await lockVocab(queries);
    } else if (isDeckGone(error) || isSystemDeck(error) || deckError(error) === "UNKNOWN_ITEM") {
      await reload();
    }
  };

  /** One action of this page at a time. */
  const attempt = async (name: Running, run: () => Promise<void>) => {
    if (started.current) {
      return;
    }
    started.current = true;
    setRunning(name);
    setOutcome(null);
    try {
      await run();
    } catch (error) {
      await settle(error);
      if (!isExamError(error)) {
        setOutcome({ kind: "failed", error: deckError(error) });
      }
    } finally {
      started.current = false;
      setRunning(null);
    }
  };

  const update = async (body: UpdateDeckRequest) => {
    await write(["update", body], (key) => api.updateDeck(deck.id, body, key));
    await reload();
  };
  /** For the dialogs, which show the failure themselves unless the page replaces them. */
  const updateFromDialog = async (body: UpdateDeckRequest) => {
    try {
      await update(body);
    } catch (error) {
      await settle(error);
      throw error;
    }
  };
  const addCards = (name: "all" | "selected", itemIds: string[] | null) =>
    attempt(name, async () => {
      const done = await write(["add", itemIds], (key) => api.addDeckCards(deck.id, itemIds, key));
      setOutcome({ kind: "added", added: done.added, had: done.already_had });
      setChosen(new Set());
      await reload();
    });

  const addFromWords = (
    <Button
      variant="secondary"
      onClick={() => {
        setDialog("pick");
      }}
    >
      {t("decks.addFromWords")}
    </Button>
  );

  return (
    <div className="vocab-stack">
      <p className="vocab-row">
        <Badge>{t(`decks.kind.${deck.kind}`)}</Badge>
        {own ? <span>{t(`decks.visible.${deck.visibility}`)}</span> : null}
        <span>{t("decks.counts", { words: deck.word_count, mine: deck.in_my_cards_count })}</span>
      </p>
      {own ? (
        <div className="vocab-row">
          <Button
            variant="secondary"
            onClick={() => {
              setDialog("edit");
            }}
          >
            {t("decks.edit")}
          </Button>
          {items.length === 0 ? null : addFromWords}
          <Button
            variant="danger-text"
            onClick={() => {
              setDialog("delete");
            }}
          >
            {t("decks.delete")}
          </Button>
        </div>
      ) : null}
      {outcome === null ? null : (
        <p ref={line} tabIndex={-1} role={outcome.kind === "failed" ? "alert" : "status"}>
          {outcome.kind === "added"
            ? t("decks.added", { added: outcome.added, had: outcome.had })
            : outcome.kind === "removed"
              ? t("decks.removed", { count: outcome.count })
              : t(`decks.error.${outcome.error}`)}
        </p>
      )}
      {items.length === 0 ? (
        <EmptyState message={t("decks.noWords")} {...(own ? { action: addFromWords } : {})} />
      ) : (
        <>
          <div className="vocab-row">
            <Button loading={running === "all"} onClick={() => void addCards("all", null)}>
              {t("decks.addAll")}
            </Button>
            <Button
              variant="secondary"
              disabled={picked.length === 0}
              loading={running === "selected"}
              onClick={() => void addCards("selected", picked)}
            >
              {t("decks.addSelected")}
            </Button>
            {own ? (
              <Button
                variant="secondary"
                disabled={picked.length === 0}
                loading={running === "remove"}
                onClick={() =>
                  void attempt("remove", async () => {
                    await update({ remove_item_ids: picked });
                    setOutcome({ kind: "removed", count: picked.length });
                    setChosen(new Set());
                  })
                }
              >
                {t("decks.remove")}
              </Button>
            ) : null}
          </div>
          <ul className="vocab-list" aria-label={t("decks.words")}>
            {items.map((item) => (
              <Item
                key={item.item_id}
                item={item}
                chosen={chosen.has(item.item_id)}
                onChoose={(checked) => {
                  const next = new Set(chosen);
                  if (checked) {
                    next.add(item.item_id);
                  } else {
                    next.delete(item.item_id);
                  }
                  setChosen(next);
                }}
              />
            ))}
          </ul>
          {more.error === null ? null : <QueryError error={more.error} onRetry={more.retry} />}
          {more.has ? (
            <div>
              <Button variant="secondary" loading={more.busy} onClick={more.load}>
                {t("list.more")}
              </Button>
            </div>
          ) : null}
        </>
      )}
      {dialog === "edit" ? (
        <DeckFormDialog
          title={t("decks.edit")}
          description={t("decks.editText")}
          submitLabel={t("decks.save")}
          initial={{ title: deck.title, visibility: deck.visibility }}
          onSubmit={async (fields) => {
            const body: UpdateDeckRequest = {
              ...(fields.title === deck.title ? {} : { title: fields.title }),
              ...(fields.visibility === deck.visibility ? {} : { visibility: fields.visibility }),
            };
            if (Object.keys(body).length > 0) {
              await updateFromDialog(body);
            }
          }}
          onClose={close}
        />
      ) : null}
      {dialog === "pick" ? (
        <AddToDeckDialog
          onAdd={(cardIds) => updateFromDialog({ add_card_ids: cardIds })}
          onClose={close}
        />
      ) : null}
      <ConfirmDialog
        open={dialog === "delete"}
        onOpenChange={(open) => {
          if (!open) {
            close();
          }
        }}
        title={t("decks.deleteTitle")}
        description={t("decks.deleteText")}
        closeLabel={t("close")}
        confirmLabel={t("decks.deleteConfirm")}
        cancelLabel={t("cancel")}
        danger
        busy={running === "delete"}
        onConfirm={() =>
          void attempt("delete", async () => {
            await write(["delete"], (key) => api.deleteDeck(deck.id, key));
            await navigate("/vocabulary/decks");
            queries.removeQueries({ queryKey: vocabKeys.deck(deck.id) });
            await queries.invalidateQueries({ queryKey: vocabKeys.decks });
          }).then(close)
        }
      />
    </div>
  );
}

function NotFound() {
  const { t } = useTranslation("vocab");
  return (
    <Notice kind="error">
      <p>{t("decks.notFound")}</p>
      <Link className="vocab-tap" to="/vocabulary/decks">
        {t("decks.toList")}
      </Link>
    </Notice>
  );
}

function Deck({ deckId }: { deckId: string }) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  useExamCheck(readVocabPrefs().games, () => void lockVocab(queries));
  const query = useInfiniteQuery({
    queryKey: vocabKeys.deck(deckId),
    queryFn: ({ pageParam }) => orLocked(api.getDeck(deckId, ITEM_PAGE_SIZE, pageParam)),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => (isLocked(page) || !page.has_more ? null : page.next_cursor),
    gcTime: 0,
  });
  const pages = query.data?.pages ?? [];
  const retry = () => void query.refetch();
  if (pages.some(isLocked)) {
    return (
      <Page title={t("tab.decks")}>
        <ExamLocked />
      </Page>
    );
  }
  const loaded = pages.flatMap((page) => (isLocked(page) ? [] : [page]));
  const deck = loaded.at(-1)?.deck;
  if (isDeckGone(query.error) || deck === undefined) {
    return (
      <Page title={t("tab.decks")}>
        {isDeckGone(query.error) ? (
          <NotFound />
        ) : query.isError ? (
          <QueryError error={query.error} onRetry={retry} />
        ) : (
          <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
        )}
      </Page>
    );
  }
  return (
    <Page title={deck.title}>
      <DeckView
        deck={deck}
        items={loaded.flatMap((page) => page.items)}
        more={{
          has: query.hasNextPage,
          busy: query.isFetchingNextPage,
          load: () => void query.fetchNextPage(),
          error: query.error,
          retry,
        }}
      />
    </Page>
  );
}

export function DeckPage() {
  const { deckId = "" } = useParams();
  return <Deck key={deckId} deckId={deckId} />;
}
