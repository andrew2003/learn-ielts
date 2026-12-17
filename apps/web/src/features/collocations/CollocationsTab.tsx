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
import {
  keepPreviousData,
  useInfiniteQuery,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useNavigate } from "react-router";

import type { CollocationSummary } from "../../api/collocations";
import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { ExamLocked } from "../vocab/ExamLocked";
import { isLocked, orLocked, vocabKeys } from "../vocab/query";
import { meaningOf } from "../vocab/text";
import { useFlushOnOpen, useOutbox } from "../vocab/use-outbox";
import { AddPhraseDialog } from "./AddPhraseDialog";
import { LessonSuggestions } from "./LessonSuggestions";
import { useSuggestions } from "./use-suggestions";
import { PATTERNS, STATES, stepKey } from "./labels";
import { PRACTICE_KINDS } from "./exercises";
import "../vocab/vocab.css";

const PAGE_SIZE = 20;
const SEARCH_DELAY_MS = 300;

export interface DeletedPhrase {
  id: string;
  phrase: string;
}

function DeletedNotice({ deleted }: { deleted: DeletedPhrase }) {
  const { t } = useTranslation("collocations");
  const api = useApi();
  const queries = useQueryClient();
  const [key] = useState(() => uuidv7());
  const [outcome, setOutcome] = useState<"restored" | "duplicate" | "failed" | null>(null);
  const restore = async () => {
    try {
      const restored = await orLocked(api.restoreCollocation(deleted.id, key));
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
        <span>{t("list.deleted", { phrase: deleted.phrase })}</span>
        <Button variant="secondary" onClick={() => void restore()}>
          {t("list.undo")}
        </Button>
      </p>
      {outcome === "duplicate" ? <p role="alert">{t("list.restoreDuplicate")}</p> : null}
      {outcome === "failed" ? <p role="alert">{t("list.restoreFailed")}</p> : null}
    </Notice>
  );
}

function Row({ item }: { item: CollocationSummary }) {
  const { t } = useTranslation("collocations");
  const { language } = useSettings();
  return (
    <li className="vocab-card">
      <p className="vocab-row">
        <Link className="vocab-tap" to={`/vocabulary/collocations/${item.id}`}>
          {item.phrase}
        </Link>
        <em>{t(`pattern.${item.pattern}`)}</em>
        {item.l1_match === "different" ? <Badge tone="warning">{t("different")}</Badge> : null}
      </p>
      <p>{meaningOf(item.meaning, language)?.text ?? t("noMeaning")}</p>
      <p className="vocab-row vocab-muted">
        <span>{t(`state.${item.state}`)}</span>
        <span>{t(stepKey(item.step))}</span>
      </p>
    </li>
  );
}

function Progress() {
  const { t } = useTranslation("collocations");
  const api = useApi();
  const query = useQuery({
    queryKey: [...vocabKeys.all, "progress"],
    queryFn: () => orLocked(api.getCollocationProgress()),
    gcTime: 0,
  });
  const data = query.data;
  if (data === undefined) {
    return query.isError ? (
      <QueryError error={query.error} onRetry={() => void query.refetch()} />
    ) : null;
  }
  if (isLocked(data)) {
    return null;
  }
  return (
    <section className="vocab-stack" aria-label={t("progress.title")}>
      <h2>{t("progress.title")}</h2>
      <p className="vocab-row">
        <span>{t("progress.learning", { count: data.learning })}</span>
        <span>{t("progress.remembered", { count: data.remembered })}</span>
      </p>
      {data.wrong_pairs.length === 0 ? null : (
        <>
          <h3>{t("progress.wrong")}</h3>
          <ul className="vocab-list">
            {data.wrong_pairs.map((pair) => (
              <li key={`${pair.collocation_id} ${pair.typed}`}>
                <Link className="vocab-tap" to={`/vocabulary/collocations/${pair.collocation_id}`}>
                  {t("progress.wrongItem", {
                    typed: pair.typed,
                    phrase: pair.phrase,
                    count: pair.count,
                  })}
                </Link>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

export function CollocationsTab() {
  const { t } = useTranslation("collocations");
  const api = useApi();
  const outbox = useOutbox();
  useFlushOnOpen(outbox.flush);
  const location = useLocation();
  const navigate = useNavigate();
  const [text, setText] = useState("");
  const [q, setQ] = useState("");
  const [state, setState] = useState<CollocationSummary["state"] | "">("");
  const [pattern, setPattern] = useState<CollocationSummary["pattern"] | "">("");
  const [different, setDifferent] = useState(false);
  const [adding, setAdding] = useState(false);
  const deleted = (location.state as { deleted?: DeletedPhrase } | null)?.deleted;

  useEffect(() => {
    const timer = setTimeout(() => {
      setQ(text.trim());
    }, SEARCH_DELAY_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [text]);

  const query = useInfiniteQuery({
    queryKey: [...vocabKeys.collocations, q, state, pattern, different],
    queryFn: ({ pageParam }) =>
      orLocked(
        api.listCollocations(
          {
            limit: PAGE_SIZE,
            ...(q === "" ? {} : { q }),
            ...(state === "" ? {} : { state }),
            ...(pattern === "" ? {} : { pattern }),
            ...(different ? { l1Match: "different" as const } : {}),
          },
          pageParam,
        ),
      ),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => (isLocked(page) || !page.has_more ? null : page.next_cursor),
    gcTime: 0,
    placeholderData: keepPreviousData,
  });
  const suggestions = useSuggestions();
  const suggested = suggestions.query.data;
  const pages = query.data?.pages ?? [];
  if (pages.some(isLocked) || isLocked(suggested)) {
    return <ExamLocked />;
  }
  const items = pages.flatMap((page) => (isLocked(page) ? [] : page.items));
  const filtered = q !== "" || state !== "" || pattern !== "" || different;
  const retry = () => void query.refetch();
  const clear = () => {
    setText("");
    setQ("");
    setState("");
    setPattern("");
    setDifferent(false);
  };
  const addButton = (
    <Button
      onClick={() => {
        setAdding(true);
      }}
    >
      {t("add.button")}
    </Button>
  );
  return (
    <div className="vocab-stack">
      {deleted === undefined ? null : <DeletedNotice key={deleted.id} deleted={deleted} />}
      {query.data === undefined ? null : <Progress />}
      <div className="vocab-row">
        <Link className="vocab-tap" to="/vocabulary/collocations/study">
          {t("study.button")}
        </Link>
        {items.length === 0 && !filtered ? null : addButton}
      </div>
      <nav className="vocab-row" aria-label={t("practice.label")}>
        {PRACTICE_KINDS.map((kind) => (
          <Link key={kind} className="vocab-tap" to={`/vocabulary/collocations/practice/${kind}`}>
            {t(`practice.kind.${kind}`)}
          </Link>
        ))}
      </nav>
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
        <SelectField
          label={t("list.pattern")}
          value={pattern}
          onChange={(event) => {
            setPattern(PATTERNS.find((known) => known === event.target.value) ?? "");
          }}
        >
          <option value="">{t("list.anyPattern")}</option>
          {PATTERNS.map((value) => (
            <option key={value} value={value}>
              {t(`pattern.${value}`)}
            </option>
          ))}
        </SelectField>
        <CheckboxField
          label={t("list.different")}
          checked={different}
          onChange={(event) => {
            setDifferent(event.target.checked);
          }}
        />
      </div>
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
          <EmptyState message={t("list.empty")} action={addButton} />
        )
      ) : (
        <>
          <ul className="vocab-list" aria-label={t("list.label")}>
            {items.map((item) => (
              <Row key={item.id} item={item} />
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
      <LessonSuggestions state={suggestions} data={suggested ?? null} />
      <AddPhraseDialog open={adding} onOpenChange={setAdding} />
    </div>
  );
}
