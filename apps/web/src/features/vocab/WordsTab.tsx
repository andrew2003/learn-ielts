import {
  Badge,
  Button,
  CheckboxField,
  EmptyState,
  LoadingState,
  Notice,
  SelectField,
  TextField,
} from "@learn-ielts/ui";
import { keepPreviousData, useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useNavigate } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import type { CardState, CardSummary } from "../../api/vocabulary";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { AddWordDialog } from "./AddWordDialog";
import { ExamLocked } from "./ExamLocked";
import { isLocked, orLocked, vocabKeys } from "./query";
import { meaningOf, posKey } from "./text";
import { useFlushOnOpen, useOutbox } from "./use-outbox";

export const PAGE_SIZE = 20;
const SEARCH_DELAY_MS = 300;
const STATES: readonly CardState[] = ["active", "known", "suspended"];

export interface DeletedCard {
  id: string;
  headword: string;
}

function DeletedNotice({ deleted }: { deleted: DeletedCard }) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  const [key] = useState(() => uuidv7());
  const [outcome, setOutcome] = useState<"restored" | "duplicate" | "failed" | null>(null);
  const restore = async () => {
    try {
      const restored = await orLocked(api.restoreCard(deleted.id, key));
      // During an exam the list below reads again and locks.
      setOutcome(isLocked(restored) ? null : "restored");
      await queries.invalidateQueries({ queryKey: vocabKeys.all });
    } catch (error) {
      const duplicate =
        error instanceof ApiError && error.errors.some((item) => item.code === "DUPLICATE");
      setOutcome(duplicate ? "duplicate" : "failed");
    }
  };
  if (outcome === "restored") {
    return <Notice kind="success">{t("list.restored")}</Notice>;
  }
  return (
    <Notice kind="info">
      <p role="status" className="vocab-row">
        <span>{t("list.deleted", { word: deleted.headword })}</span>
        <Button variant="secondary" onClick={() => void restore()}>
          {t("list.undo")}
        </Button>
      </p>
      {outcome === "duplicate" ? <p role="alert">{t("list.restoreDuplicate")}</p> : null}
      {outcome === "failed" ? <p role="alert">{t("list.restoreFailed")}</p> : null}
    </Notice>
  );
}

function Row({ card }: { card: CardSummary }) {
  const { t } = useTranslation("vocab");
  const { language } = useSettings();
  return (
    <li className="vocab-card">
      <p className="vocab-row">
        <Link className="vocab-tap" to={`/vocabulary/words/${card.id}`}>
          {card.headword}
        </Link>
        {card.pos === null ? null : <em>{t(posKey(card.pos))}</em>}
        <Badge>{t(`state.${card.state}`)}</Badge>
        {card.needs_check ? <Badge tone="warning">{t("needsCheck")}</Badge> : null}
      </p>
      <p>{meaningOf(card.meaning, language)?.text ?? t("noMeaning")}</p>
    </li>
  );
}

export function WordsTab() {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const outbox = useOutbox();
  useFlushOnOpen(outbox.flush);
  const location = useLocation();
  const navigate = useNavigate();
  const [text, setText] = useState("");
  const [q, setQ] = useState("");
  const [state, setState] = useState<CardState | "">("");
  const [needsCheck, setNeedsCheck] = useState(false);
  const [adding, setAdding] = useState(false);
  const deleted = (location.state as { deleted?: DeletedCard } | null)?.deleted;

  useEffect(() => {
    const timer = setTimeout(() => {
      setQ(text.trim());
    }, SEARCH_DELAY_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [text]);

  const query = useInfiniteQuery({
    queryKey: [...vocabKeys.cards, q, state, needsCheck],
    queryFn: ({ pageParam }) =>
      orLocked(
        api.listCards(
          {
            limit: PAGE_SIZE,
            ...(q === "" ? {} : { q }),
            ...(state === "" ? {} : { state }),
            ...(needsCheck ? { needsCheck } : {}),
          },
          pageParam,
        ),
      ),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => (isLocked(page) || !page.has_more ? null : page.next_cursor),
    gcTime: 0,
    placeholderData: keepPreviousData,
  });
  const pages = query.data?.pages ?? [];
  if (pages.some(isLocked)) {
    return <ExamLocked />;
  }
  const items = pages.flatMap((page) => (isLocked(page) ? [] : page.items));
  const filtered = q !== "" || state !== "" || needsCheck;
  const retry = () => void query.refetch();
  const clear = () => {
    setText("");
    setQ("");
    setState("");
    setNeedsCheck(false);
  };
  return (
    <div className="vocab-stack">
      {deleted === undefined ? null : <DeletedNotice key={deleted.id} deleted={deleted} />}
      <div className="vocab-row">
        <TextField
          label={t("list.search")}
          type="search"
          value={text}
          maxLength={100}
          onChange={(event) => {
            setText(event.target.value);
            if (deleted !== undefined) {
              void navigate(location.pathname, { replace: true });
            }
          }}
        />
        <SelectField
          label={t("list.state")}
          value={state}
          onChange={(event) => {
            setState(STATES.find((known) => known === event.target.value) ?? "");
          }}
        >
          <option value="">{t("list.anyState")}</option>
          {STATES.map((value) => (
            <option key={value} value={value}>
              {t(`state.${value}`)}
            </option>
          ))}
        </SelectField>
        <CheckboxField
          label={t("list.needsCheck")}
          checked={needsCheck}
          onChange={(event) => {
            setNeedsCheck(event.target.checked);
          }}
        />
      </div>
      <Link className="vocab-tap" to="/vocabulary/words/import">
        {t("import.button")}
      </Link>
      {query.data === undefined ? (
        query.isError ? (
          <QueryError error={query.error} onRetry={retry} />
        ) : (
          <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
        )
      ) : items.length === 0 ? (
        filtered ? (
          <EmptyState
            message={t("list.noMatch")}
            action={
              <Button variant="secondary" onClick={clear}>
                {t("list.clear")}
              </Button>
            }
          />
        ) : (
          <EmptyState
            message={t("list.empty")}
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
        )
      ) : (
        <>
          <ul className="vocab-list" aria-label={t("list.label")}>
            {items.map((card) => (
              <Row key={card.id} card={card} />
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
      <AddWordDialog open={adding} onOpenChange={setAdding} />
    </div>
  );
}
