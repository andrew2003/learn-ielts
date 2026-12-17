import { Button, EmptyState, LoadingState, Notice, TextField } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import type { ReactNode, SyntheticEvent } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type {
  CollocationAnswerRequest,
  CollocationAnswerResult,
  CollocationSession,
  CollocationSessionItem,
} from "../../api/collocations";
import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { systemClock } from "../import/review/audio-env";
import { ExamLocked } from "../vocab/ExamLocked";
import { FocusedHeading } from "../vocab/FocusedHeading";
import { readVocabPrefs } from "../vocab/prefs";
import { isLocked, lockVocab, orLocked, vocabKeys } from "../vocab/query";
import { meaningOf } from "../vocab/text";
import { useExamCheck } from "../vocab/use-exam-check";
import { rangesInSentence } from "./phrase";
import "../vocab/vocab.css";

const LIMIT = 10;
const MAX_ANSWER = 500;
const LIST = "/vocabulary/collocations";

type Notable = "wrongStep" | "gone" | null;

function Marked({ sentence, phrase }: { sentence: string; phrase: string | null }) {
  const ranges = phrase === null ? null : rangesInSentence(phrase, sentence);
  if (ranges === null) {
    return <p>{sentence}</p>;
  }
  const parts: ReactNode[] = [];
  let from = 0;
  for (const [start, end] of ranges) {
    parts.push(sentence.slice(from, start), <mark key={start}>{sentence.slice(start, end)}</mark>);
    from = end;
  }
  parts.push(sentence.slice(from));
  return <p>{parts}</p>;
}

interface StepProps {
  item: CollocationSessionItem;
  value: string;
  onChange: (value: string) => void;
  onSubmit: (value: string) => void;
  busy: boolean;
  error: string | null;
}

/** One step of one phrase. Its first control takes the focus when it appears. */
function Step({ item, value, onChange, onSubmit, busy, error }: StepProps) {
  const { t } = useTranslation("collocations");
  const { language } = useSettings();
  const first = useRef<HTMLButtonElement & HTMLInputElement & HTMLTextAreaElement>(null);
  const areaId = useId();
  useEffect(() => {
    first.current?.focus();
  }, []);
  const meaning = meaningOf(item.meaning, language)?.text ?? t("noMeaning");
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    const typing = item.step === "recall" || item.step === "revisit" || item.step === "produce";
    if (typing && value.trim() === "") {
      return;
    }
    onSubmit(item.step === "notice" ? "" : value);
  };
  const action = (label: string, disabled = false) => (
    <div>
      <Button type="submit" loading={busy} disabled={disabled}>
        {label}
      </Button>
    </div>
  );
  const about = (
    <>
      <p className="vocab-row">
        <span>{meaning}</span>
        <em>{t(`pattern.${item.pattern}`)}</em>
      </p>
      {item.l1_match === "different" ? <p>{t("different")}</p> : null}
    </>
  );

  const body = () => {
    if (item.step === "notice") {
      return (
        <>
          <p className="vocab-big">{item.phrase}</p>
          {about}
          {item.sentence === null ? null : <Marked sentence={item.sentence} phrase={item.phrase} />}
          <div>
            <Button ref={first} type="submit" loading={busy}>
              {t("study.continue")}
            </Button>
          </div>
        </>
      );
    }
    if (item.step === "contrast") {
      if (item.choices.length === 0) {
        return (
          <>
            {about}
            <div>
              <Button ref={first} type="submit" loading={busy}>
                {t("study.guess")}
              </Button>
            </div>
          </>
        );
      }
      return (
        <>
          {about}
          <fieldset className="vocab-fieldset">
            <legend>{t("study.choose")}</legend>
            {item.choices.map((choice, index) => (
              <label key={choice.text} className="vocab-choice">
                <input
                  ref={index === 0 ? first : undefined}
                  type="radio"
                  name={areaId}
                  checked={value === choice.text}
                  onChange={() => {
                    onChange(choice.text);
                  }}
                />
                <span>{choice.text}</span>
              </label>
            ))}
          </fieldset>
          {action(t("study.check"), value === "")}
        </>
      );
    }
    if (item.step === "produce") {
      return (
        <>
          <p className="vocab-big">{item.phrase}</p>
          <p>{meaning}</p>
          <div className="ui-field">
            <label className="ui-field__label" htmlFor={areaId}>
              {t("study.produce")}
            </label>
            <div id={`${areaId}-hint`} className="ui-field__hint">
              {t("study.produceHint")}
            </div>
            <textarea
              ref={first}
              id={areaId}
              className="vocab-textarea"
              value={value}
              maxLength={MAX_ANSWER}
              aria-describedby={`${areaId}-hint`}
              aria-invalid={error === null ? undefined : true}
              onChange={(event) => {
                onChange(event.target.value);
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
                  event.preventDefault();
                  event.currentTarget.form?.requestSubmit();
                }
              }}
            />
            {error === null ? null : <div className="ui-field__error">{error}</div>}
          </div>
          {action(t("study.check"))}
        </>
      );
    }
    return (
      <>
        {about}
        {item.sentence === null ? null : <p>{item.sentence}</p>}
        <TextField
          ref={first}
          label={t("study.recall")}
          value={value}
          maxLength={MAX_ANSWER}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          {...(error === null ? {} : { error })}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
        {action(t("study.check"))}
      </>
    );
  };

  return (
    <form className="vocab-card" noValidate onSubmit={submit}>
      <h2>{t(`step.${item.step}`)}</h2>
      {body()}
    </form>
  );
}

function Result({
  result,
  onNext,
}: {
  result: CollocationAnswerResult & { judged: boolean };
  onNext: () => void;
}) {
  const { t } = useTranslation("collocations");
  const title = !result.judged ? "study.shown" : result.correct ? "study.right" : "study.wrong";
  return (
    <div className="vocab-card">
      <FocusedHeading>{t(title)}</FocusedHeading>
      {result.feedback === "CLOSE_SPELLING" ? <p>{t("study.close")}</p> : null}
      {result.accepted.length === 0 ? null : (
        <p>{t("study.accepted", { forms: result.accepted.join(", ") })}</p>
      )}
      {!result.correct && result.next !== null && result.next.step === "recall" ? (
        <p>{t("study.tryAgain")}</p>
      ) : null}
      <div>
        <Button onClick={onNext}>{t("study.next")}</Button>
      </div>
    </div>
  );
}

interface Sent {
  signature: string;
  body: CollocationAnswerRequest;
  key: string;
}

interface RunnerProps {
  session: CollocationSession & { id: string };
  notice: Notable;
  onRestart: (notice: Notable) => void;
  onLocked: () => void;
}

function Runner({ session, notice, onRestart, onLocked }: RunnerProps) {
  const { t } = useTranslation("collocations");
  const api = useApi();
  const { games } = readVocabPrefs();
  useExamCheck(games, onLocked);
  const [items, setItems] = useState(session.items);
  const [index, setIndex] = useState(0);
  const [turn, setTurn] = useState(0);
  const [value, setValue] = useState("");
  const [result, setResult] = useState<(CollocationAnswerResult & { judged: boolean }) | null>(
    null,
  );
  const [counts, setCounts] = useState({ finished: 0, skipped: 0 });
  const [gone, setGone] = useState(false);
  const [fault, setFault] = useState<"failed" | "invalid" | "missing" | null>(null);
  const [busy, setBusy] = useState(false);
  const sending = useRef(false);
  const sent = useRef<Sent | null>(null);
  const [shownAt, setShownAt] = useState(() => systemClock.now());
  const item = items[index];

  const fresh = () => {
    setTurn((current) => current + 1);
    setValue("");
    setResult(null);
    setFault(null);
    setShownAt(systemClock.now());
  };

  const pass = (kind: "finished" | "skipped" | "gone") => {
    if (kind === "gone") {
      setGone(true);
    } else {
      setGone(false);
      setCounts((current) => ({ ...current, [kind]: current[kind] + 1 }));
    }
    setIndex((current) => current + 1);
    fresh();
  };

  const advance = (next: CollocationSessionItem | null) => {
    if (next === null) {
      pass("finished");
      return;
    }
    setGone(false);
    setItems((current) => current.map((old, at) => (at === index ? next : old)));
    fresh();
  };

  const submit = async (given: string) => {
    if (item === undefined || sending.current) {
      return;
    }
    // The same answer keeps its operation and key until the server has said what it did with it.
    const signature = JSON.stringify([item.collocation_id, item.step, given]);
    const attempt =
      sent.current?.signature === signature
        ? sent.current
        : {
            signature,
            key: uuidv7(),
            body: {
              op_id: uuidv7(),
              collocation_id: item.collocation_id,
              step: item.step,
              value: given,
              elapsed_ms: Math.max(Math.round(systemClock.now() - shownAt), 0),
            },
          };
    sent.current = attempt;
    sending.current = true;
    setBusy(true);
    setFault(null);
    try {
      const reply = await orLocked(
        api.answerCollocationStep(session.id, attempt.body, attempt.key),
      );
      if (isLocked(reply)) {
        onLocked();
        return;
      }
      sent.current = null;
      if (reply.feedback === "PHRASE_MISSING" && reply.next !== null) {
        const next = reply.next;
        setItems((current) => current.map((old, at) => (at === index ? next : old)));
        setFault("missing");
      } else if (item.step === "notice") {
        advance(reply.next);
      } else {
        const judged = item.step !== "contrast" || item.choices.length > 0;
        setGone(false);
        setResult({ ...reply, judged });
      }
    } catch (error) {
      if (error instanceof ApiError && error.status < 500) {
        sent.current = null;
      }
      if (error instanceof ApiError && error.status === 409 && error.code === "WRONG_STEP") {
        onRestart("wrongStep");
      } else if (error instanceof ApiError && error.status === 404) {
        pass("gone");
      } else if (
        error instanceof ApiError &&
        error.errors.some((entry) => entry.field === "value")
      ) {
        setFault("invalid");
      } else {
        setFault("failed");
      }
    } finally {
      sending.current = false;
      setBusy(false);
    }
  };

  const messages = (
    <>
      {notice === "wrongStep" ? <Notice kind="warning">{t("study.wrongStep")}</Notice> : null}
      {gone ? <Notice kind="info">{t("study.gone")}</Notice> : null}
    </>
  );

  if (item === undefined) {
    return (
      <div className="vocab-stack">
        {messages}
        <FocusedHeading>{t("study.end")}</FocusedHeading>
        <p>{t("study.finished", { count: counts.finished })}</p>
        {counts.skipped === 0 ? null : <p>{t("study.skipped", { count: counts.skipped })}</p>}
        <div>
          <Button
            onClick={() => {
              onRestart(null);
            }}
          >
            {t("study.more")}
          </Button>
        </div>
        <Link className="vocab-tap" to={LIST}>
          {t("back")}
        </Link>
      </div>
    );
  }
  return (
    <div className="vocab-stack">
      {messages}
      <p>{t("study.progress", { current: index + 1, total: items.length })}</p>
      {fault === "failed" ? (
        <Notice kind="error">
          <p>{t("study.failed")}</p>
          <Button variant="secondary" loading={busy} onClick={() => void submit(value)}>
            {t("retry")}
          </Button>
        </Notice>
      ) : null}
      {fault === "missing" ? <Notice kind="warning">{t("study.missing")}</Notice> : null}
      {result === null ? (
        <>
          <Step
            key={turn}
            item={item}
            value={value}
            onChange={setValue}
            onSubmit={(given) => void submit(given)}
            busy={busy}
            error={fault === "invalid" ? t("study.invalid") : null}
          />
          <div>
            <Button
              variant="secondary"
              disabled={busy}
              onClick={() => {
                pass("skipped");
              }}
            >
              {t("study.skip")}
            </Button>
          </div>
        </>
      ) : (
        <Result
          result={result}
          onNext={() => {
            advance(result.next);
          }}
        />
      )}
    </div>
  );
}

export function StudyPage() {
  const { t } = useTranslation("collocations");
  const api = useApi();
  const queries = useQueryClient();
  // A new key for every visit: the server answers with today's unfinished session.
  const [open, setOpen] = useState<{ key: string; notice: Notable }>(() => ({
    key: uuidv7(),
    notice: null,
  }));
  const query = useQuery({
    queryKey: [...vocabKeys.all, "study", open.key],
    queryFn: () => orLocked(api.startCollocationSession(LIMIT, open.key)),
    gcTime: 0,
    staleTime: Infinity,
    refetchOnReconnect: false,
    refetchOnWindowFocus: false,
  });
  const retry = () => void query.refetch();
  const body = () => {
    const data = query.data;
    if (data === undefined) {
      return query.isError ? (
        <QueryError error={query.error} onRetry={retry} />
      ) : (
        <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
      );
    }
    if (isLocked(data)) {
      return <ExamLocked />;
    }
    if (data.id === null) {
      return (
        <EmptyState
          message={t("study.none")}
          action={
            <Link className="vocab-tap" to={LIST}>
              {t("back")}
            </Link>
          }
        />
      );
    }
    return (
      <Runner
        key={open.key}
        session={{ ...data, id: data.id }}
        notice={open.notice}
        onRestart={(notice) => {
          setOpen({ key: uuidv7(), notice });
        }}
        onLocked={() => void lockVocab(queries)}
      />
    );
  };
  return <Page title={t("study.title")}>{body()}</Page>;
}
