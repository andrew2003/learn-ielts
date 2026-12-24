import {
  Badge,
  Button,
  CheckboxField,
  ConfirmDialog,
  EmptyState,
  Icon,
  LoadingState,
  Notice,
  SelectField,
} from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { Card, CardState } from "../../api/vocabulary";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { audioEnv } from "../import/review/audio-env";
import type { AudioLike } from "../import/review/audio-env";
import { isOfflineAudio, loadOfflineAudio } from "../offline/audio";
import { cambridgeUrl, DICTIONARY_SOURCES } from "./cambridge";
import { CardFields } from "./CardFields";
import { HeardSection } from "./clips/HeardSection";
import { ExamLocked } from "./ExamLocked";
import { intentKeys } from "./intent";
import { isLocked, lockVocab, orLocked, vocabKeys } from "./query";
import { dateText, meaningOf, posKey } from "./text";
import { useFlushOnOpen, useOutbox } from "./use-outbox";
import "./vocab.css";

export const AUTOFILL_POLL_MS = 3000;
export const AUTOFILL_LIMIT_MS = 120_000;
const STATES: readonly CardState[] = ["active", "known", "suspended"];
const FILLABLE = ["pos", "ipa_uk", "ipa_us", "topic", "cefr"] as const;
const FILLABLE_LISTS = ["word_family", "paraphrases", "collocations"] as const;

const hasEmptyField = (card: Card): boolean =>
  FILLABLE.some((field) => card[field] === null) ||
  FILLABLE_LISTS.some((field) => card[field].length === 0) ||
  card.meaning.vi === null ||
  card.meaning.en === null;

function AudioButton({ url, label }: { url: string; label: string }) {
  const audio = useRef<AudioLike | null>(null);
  const stored = useRef<string | null>(null);
  useEffect(
    () => () => {
      audio.current?.pause();
      if (stored.current !== null) {
        URL.revokeObjectURL(stored.current);
        stored.current = null;
      }
    },
    [url],
  );
  const start = (source: string) => {
    audio.current ??= audioEnv.createAudio();
    audio.current.src = source;
    // A sound that cannot be played leaves the button as it is.
    void audio.current.play().catch(() => undefined);
  };
  const play = () => {
    if (!isOfflineAudio(url)) {
      start(url);
    } else if (stored.current !== null) {
      start(stored.current);
    } else {
      void loadOfflineAudio(url).then((source) => {
        if (source !== null) {
          stored.current = source;
          start(source);
        }
      });
    }
  };
  return (
    <Button variant="secondary" onClick={play}>
      <Icon name="play" /> {label}
    </Button>
  );
}

function Autofill({ card, onFill }: { card: Card; onFill: () => void }) {
  const { t } = useTranslation("vocab");
  const queries = useQueryClient();
  const [slow, setSlow] = useState(false);
  const pending = card.autofill === "pending";

  useEffect(() => {
    if (!pending || slow) {
      return undefined;
    }
    const poll = setInterval(() => {
      // A read that takes longer than the interval must be allowed to finish.
      void queries.refetchQueries({ queryKey: vocabKeys.card(card.id) }, { cancelRefetch: false });
    }, AUTOFILL_POLL_MS);
    return () => {
      clearInterval(poll);
    };
  }, [pending, slow, queries, card.id]);

  useEffect(() => {
    if (!pending) {
      setSlow(false);
      return undefined;
    }
    if (slow) {
      return undefined;
    }
    const limit = setTimeout(() => {
      setSlow(true);
    }, AUTOFILL_LIMIT_MS);
    return () => {
      clearTimeout(limit);
    };
  }, [pending, slow]);

  if (pending) {
    return slow ? (
      <p role="status" className="vocab-row">
        {t("card.stillFilling")}
        <Button
          variant="secondary"
          onClick={() => {
            setSlow(false);
          }}
        >
          {t("card.checkAgain")}
        </Button>
      </p>
    ) : (
      <p role="status">{t("card.filling")}</p>
    );
  }
  if (card.autofill === "failed") {
    return (
      <Notice kind="error">
        <p>{t("card.fillFailed")}</p>
        <Button variant="secondary" onClick={onFill}>
          {t("card.fillRetry")}
        </Button>
      </Notice>
    );
  }
  return hasEmptyField(card) ? (
    <div>
      <Button variant="secondary" onClick={onFill}>
        {t("card.fill")}
      </Button>
    </div>
  ) : null;
}

function CardView({ card, onLocked }: { card: Card; onLocked: () => void }) {
  const { t } = useTranslation("vocab");
  const { language } = useSettings();
  const api = useApi();
  const queries = useQueryClient();
  const navigate = useNavigate();
  const [write] = useState(intentKeys);
  const [problem, setProblem] = useState<
    "stateFailed" | "checkFailed" | "fillFailed" | "editedElsewhere" | "deleteFailed" | null
  >(null);
  const [confirming, setConfirming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const key = vocabKeys.card(card.id);

  const store = (next: Card) => {
    queries.setQueryData(key, next);
  };

  const change = async (
    body: unknown,
    run: (key: string) => Promise<Card>,
    failure: "stateFailed" | "checkFailed",
  ) => {
    setProblem(null);
    try {
      const next = await orLocked(write(body, run));
      if (isLocked(next)) {
        onLocked();
      } else {
        store(next);
      }
    } catch {
      setProblem(failure);
    }
  };

  const fill = async () => {
    setProblem(null);
    try {
      await write(["fill", card.id], (id) => api.autofillCard(card.id, id));
      store({ ...card, autofill: "pending" });
    } catch {
      setProblem("fillFailed");
    }
  };

  const remove = async () => {
    setDeleting(true);
    setProblem(null);
    try {
      await write(["delete", card.id, card.revision], (id) =>
        api.deleteCard(card.id, card.revision, id),
      );
      await navigate("/vocabulary/words", {
        state: { deleted: { id: card.id, headword: card.headword } },
      });
    } catch (error) {
      if (error instanceof ApiError && error.code === "DELETED_BUT_EDITED") {
        await queries.refetchQueries({ queryKey: key });
        setProblem("editedElsewhere");
      } else {
        setProblem("deleteFailed");
      }
    } finally {
      setDeleting(false);
      setConfirming(false);
    }
  };

  const meaning = meaningOf(card.meaning, language);
  const useEnabled = card.memories.some((item) => item.memory === "use" && item.enabled);
  return (
    <Page title={card.headword}>
      <div className="vocab-stack">
        <p className="vocab-row">
          {card.pos === null ? null : <em>{t(posKey(card.pos))}</em>}
          <span>{meaning?.text ?? t("noMeaning")}</span>
          {card.needs_check ? <Badge tone="warning">{t("needsCheck")}</Badge> : null}
        </p>
        <div className="vocab-row">
          {card.audio_uk_url === null ? null : (
            <AudioButton url={card.audio_uk_url} label={t("audio.uk")} />
          )}
          {card.audio_us_url === null ? null : (
            <AudioButton url={card.audio_us_url} label={t("audio.us")} />
          )}
        </div>
        {card.image_url === null ? null : (
          <img
            className="vocab-image"
            src={card.image_url}
            alt={t("session.imageAlt", { word: card.headword })}
          />
        )}
        {problem === null ? null : <Notice kind="error">{t(`card.${problem}`)}</Notice>}
        <Autofill card={card} onFill={() => void fill()} />

        <h2>{t("card.fields")}</h2>
        <CardFields card={card} onSaved={store} onLocked={onLocked} />

        <SelectField
          label={t("card.state")}
          value={card.state}
          onChange={(event) => {
            const state = STATES.find((known) => known === event.target.value);
            if (state !== undefined) {
              void change(
                ["state", card.id, state],
                (id) => api.setCardState(card.id, { state }, id),
                "stateFailed",
              );
            }
          }}
        >
          {STATES.map((value) => (
            <option key={value} value={value}>
              {t(`state.${value}`)}
            </option>
          ))}
        </SelectField>
        <CheckboxField
          label={t("card.useMemory")}
          checked={useEnabled}
          onChange={(event) => {
            const on = event.target.checked;
            void change(
              ["use", card.id, on],
              (id) => api.setCardState(card.id, { use_memory: on }, id),
              "stateFailed",
            );
          }}
        />

        <a
          className="vocab-tap"
          href={cambridgeUrl(card.headword)}
          target="_blank"
          rel="noopener noreferrer"
        >
          {t("card.cambridge")}
        </a>
        <CheckboxField
          label={t("card.checked")}
          checked={card.cambridge_checked_at !== null}
          onChange={(event) => {
            const verified = event.target.checked;
            void change(
              ["verify", card.id, verified],
              (id) => api.verifyCardWithCambridge(card.id, verified, id),
              "checkFailed",
            );
          }}
        />
        {card.cambridge_checked_at === null ? null : (
          <p className="vocab-muted">
            {t("card.checkedOn", { date: dateText(card.cambridge_checked_at, language) })}
          </p>
        )}

        <h2>{t("card.sentences")}</h2>
        {card.contexts.length === 0 ? (
          <p>{t("card.noSentences")}</p>
        ) : (
          <ul className="vocab-list">
            {card.contexts.map((context) => (
              <li key={context.id} className="vocab-card">
                <p>{context.sentence}</p>
                <p className="vocab-muted">{t(`card.from.${context.source_kind}`)}</p>
              </li>
            ))}
          </ul>
        )}

        <HeardSection card={card} onCard={store} onLocked={onLocked} />

        <h2>{t("card.schedule")}</h2>
        <ul className="vocab-list">
          {card.memories.map((item) => (
            <li key={item.memory} className="vocab-row">
              <strong>{t(`card.memory.${item.memory}`)}</strong>
              <span>
                {!item.enabled
                  ? t("card.off")
                  : item.due_at === null
                    ? t("card.notStarted")
                    : t("card.next", { date: dateText(item.due_at, language) })}
              </span>
            </li>
          ))}
        </ul>

        {card.fields.some((info) => info.source === "original") ? (
          <div className="vocab-muted">
            <h2>{t("add.sources")}</h2>
            <ul>
              {DICTIONARY_SOURCES.map((credit) => (
                <li key={credit.source}>
                  <a href={credit.url} target="_blank" rel="noopener noreferrer">
                    {credit.source}
                  </a>{" "}
                  <span>{credit.licence}</span>
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        <div className="vocab-row">
          <Button
            variant="danger-text"
            onClick={() => {
              setConfirming(true);
            }}
          >
            {t("card.delete")}
          </Button>
          <Link className="vocab-tap" to="/vocabulary/words">
            {t("toWords")}
          </Link>
        </div>
        <ConfirmDialog
          open={confirming}
          onOpenChange={setConfirming}
          title={t("card.deleteTitle")}
          description={t("card.deleteText")}
          closeLabel={t("close")}
          cancelLabel={t("cancel")}
          confirmLabel={t("card.deleteConfirm")}
          onConfirm={() => void remove()}
          busy={deleting}
          danger
        />
      </div>
    </Page>
  );
}

export function CardPage() {
  const { t } = useTranslation("vocab");
  const { cardId = "" } = useParams();
  const api = useApi();
  const queries = useQueryClient();
  const outbox = useOutbox();
  useFlushOnOpen(outbox.flush);
  const query = useQuery({
    queryKey: vocabKeys.card(cardId),
    queryFn: () => orLocked(api.getCard(cardId)),
    gcTime: 0,
  });
  const retry = () => void query.refetch();
  if (query.data !== undefined && isLocked(query.data)) {
    return (
      <Page title={t("title")}>
        <ExamLocked />
      </Page>
    );
  }
  if (query.error instanceof ApiError && query.error.status === 404) {
    return (
      <Page title={t("title")}>
        <EmptyState
          message={t("card.notFound")}
          action={
            <Link className="vocab-tap" to="/vocabulary/words">
              {t("toWords")}
            </Link>
          }
        />
      </Page>
    );
  }
  if (query.data === undefined) {
    return (
      <Page title={t("title")}>
        {query.isError ? (
          <QueryError error={query.error} onRetry={retry} />
        ) : (
          <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
        )}
      </Page>
    );
  }
  return <CardView key={cardId} card={query.data} onLocked={() => void lockVocab(queries)} />;
}
