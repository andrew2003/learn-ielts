import { Button, EmptyState, LoadingState, TextField } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import type { SyntheticEvent } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../api/context";
import { uuidv7 } from "../../api/uuid";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { systemClock } from "../import/review/audio-env";
import { ExamLocked } from "../vocab/ExamLocked";
import { FocusedHeading } from "../vocab/FocusedHeading";
import { appendReview } from "../vocab/outbox";
import { OutboxStatus } from "../vocab/OutboxStatus";
import { readVocabPrefs } from "../vocab/prefs";
import { isLocked, lockVocab, orLocked, vocabKeys } from "../vocab/query";
import { meaningOf } from "../vocab/text";
import { useExamCheck } from "../vocab/use-exam-check";
import { useFlushOnOnline, useOutbox } from "../vocab/use-outbox";
import { huntRight, judge, PRACTICE_KINDS, sentenceWords } from "./exercises";
import type { Exercise, PracticeKind, Verdict } from "./exercises";
import { buildRound } from "./pool";
import "../vocab/vocab.css";

const MAX_ANSWER = 500;
const LIST = "/vocabulary/collocations";

interface QuestionProps {
  kind: PracticeKind;
  exercise: Exercise;
  onAnswer: (verdict: Verdict) => void;
}

function Hunt({ exercise, onAnswer, locked }: Omit<QuestionProps, "kind"> & { locked: boolean }) {
  const { t } = useTranslation("collocations");
  const [chosen, setChosen] = useState<ReadonlySet<number>>(new Set());
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    first.current?.focus();
  }, []);
  const { words, rest } = sentenceWords(exercise.sentence ?? "");
  const toggle = (index: number) => {
    setChosen((current) => {
      const next = new Set(current);
      if (!next.delete(index)) {
        next.add(index);
      }
      return next;
    });
  };
  return (
    <>
      <p>{t("practice.hunt")}</p>
      <p className="vocab-sentence">
        {words.map((word, index) => (
          <span key={word.from}>
            {word.before}
            <button
              ref={index === 0 ? first : undefined}
              type="button"
              className="vocab-word"
              aria-pressed={chosen.has(index)}
              disabled={locked}
              onClick={() => {
                toggle(index);
              }}
            >
              {word.text}
            </button>
          </span>
        ))}
        {rest}
      </p>
      {locked ? null : (
        <div>
          <Button
            disabled={chosen.size === 0}
            onClick={() => {
              onAnswer(huntRight(exercise, chosen) ? "right" : "wrong");
            }}
          >
            {t("practice.check")}
          </Button>
        </div>
      )}
    </>
  );
}

function Typed({
  kind,
  exercise,
  onAnswer,
  locked,
}: QuestionProps & { kind: Exclude<PracticeKind, "hunt">; locked: boolean }) {
  const { t } = useTranslation("collocations");
  const { language } = useSettings();
  const [value, setValue] = useState("");
  const first = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const areaId = useId();
  useEffect(() => {
    first.current?.focus();
  }, []);
  const meaning = meaningOf(exercise.meaning, language)?.text;
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (!locked && value.trim() !== "") {
      onAnswer(judge(kind, exercise, value));
    }
  };
  return (
    <form className="vocab-stack" noValidate onSubmit={submit}>
      {kind === "write" ? <p className="vocab-big">{exercise.phrase}</p> : null}
      {meaning === undefined ? null : <p>{t("practice.meaning", { meaning })}</p>}
      {exercise.wrong === null ? null : <p>{t("practice.fix", { wrong: exercise.wrong })}</p>}
      {exercise.sentence === null ? null : <p>{exercise.sentence}</p>}
      {kind === "write" ? (
        <div className="ui-field">
          <label className="ui-field__label" htmlFor={areaId}>
            {t("practice.writeLabel")}
          </label>
          <textarea
            ref={first}
            id={areaId}
            className="vocab-textarea"
            value={value}
            readOnly={locked}
            maxLength={MAX_ANSWER}
            onChange={(event) => {
              setValue(event.target.value);
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
                event.preventDefault();
                event.currentTarget.form?.requestSubmit();
              }
            }}
          />
        </div>
      ) : (
        <TextField
          ref={first}
          label={kind === "fix" ? t("practice.fixLabel") : t("practice.fillLabel")}
          value={value}
          readOnly={locked}
          maxLength={MAX_ANSWER}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          onChange={(event) => {
            setValue(event.target.value);
          }}
        />
      )}
      {locked ? null : (
        <div>
          <Button type="submit">{t("practice.check")}</Button>
        </div>
      )}
    </form>
  );
}

function Runner({
  kind,
  round,
  onAgain,
  onLocked,
}: {
  kind: PracticeKind;
  round: Exercise[];
  onAgain: () => void;
  onLocked: () => void;
}) {
  const { t } = useTranslation("collocations");
  const outbox = useOutbox();
  const { flush, userId } = outbox;
  useFlushOnOnline(flush);
  const { games } = readVocabPrefs();
  useExamCheck(games, onLocked);
  const [index, setIndex] = useState(0);
  const [score, setScore] = useState(0);
  const [verdict, setVerdict] = useState<Verdict | null>(null);
  const [shownAt, setShownAt] = useState(() => systemClock.now());
  const rated = useRef(new Set<number>());
  const exercise = round[index];

  const answer = (given: Verdict) => {
    if (exercise === undefined || rated.current.has(index)) {
      return;
    }
    rated.current.add(index);
    setVerdict(given);
    setScore((current) => current + (given === "right" ? 1 : 0));
    appendReview(userId, {
      op_id: uuidv7(),
      card_id: exercise.id,
      memory: kind === "hunt" ? "read" : "use",
      game: "flashcard",
      rating: given === "right" ? "good" : "again",
      elapsed_ms: Math.max(Math.round(systemClock.now() - shownAt), 0),
      reviewed_at: new Date(systemClock.now()).toISOString(),
    });
    void flush();
  };

  if (exercise === undefined) {
    return (
      <div className="vocab-stack">
        <FocusedHeading>{t("practice.end")}</FocusedHeading>
        <p>{t("practice.score", { right: score, total: round.length })}</p>
        <OutboxStatus outbox={outbox} />
        <div>
          <Button onClick={onAgain}>{t("practice.again")}</Button>
        </div>
        <Link className="vocab-tap" to={LIST}>
          {t("back")}
        </Link>
      </div>
    );
  }
  return (
    <div className="vocab-stack">
      <p>{t("practice.progress", { current: index + 1, total: round.length })}</p>
      <OutboxStatus outbox={outbox} quiet />
      <div key={index} className="vocab-card">
        {kind === "hunt" ? (
          <Hunt exercise={exercise} onAnswer={answer} locked={verdict !== null} />
        ) : (
          <Typed kind={kind} exercise={exercise} onAnswer={answer} locked={verdict !== null} />
        )}
      </div>
      {verdict === null ? null : (
        <div className="vocab-card">
          <FocusedHeading key={index}>
            {verdict === "right" ? t("practice.right") : t("practice.wrong")}
          </FocusedHeading>
          {verdict === "almost" ? <p>{t("practice.almost")}</p> : null}
          <p>{t("practice.answer", { phrase: exercise.phrase })}</p>
          <div>
            <Button
              onClick={() => {
                setVerdict(null);
                setIndex((current) => current + 1);
                setShownAt(systemClock.now());
              }}
            >
              {t("practice.next")}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

function Practice({ kind }: { kind: PracticeKind }) {
  const { t } = useTranslation("collocations");
  const api = useApi();
  const queries = useQueryClient();
  const [run, setRun] = useState(0);
  const query = useQuery({
    queryKey: [...vocabKeys.all, "practice", kind, run],
    queryFn: () => orLocked(buildRound(api, kind)),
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
    if (data.length === 0) {
      return (
        <EmptyState
          message={t("practice.none")}
          action={
            <Link className="vocab-tap" to={`${LIST}/study`}>
              {t("practice.study")}
            </Link>
          }
        />
      );
    }
    return (
      <Runner
        key={run}
        kind={kind}
        round={data}
        onAgain={() => {
          setRun((current) => current + 1);
        }}
        onLocked={() => void lockVocab(queries)}
      />
    );
  };
  return <Page title={t(`practice.kind.${kind}`)}>{body()}</Page>;
}

export function PracticeRoute() {
  const { kind } = useParams();
  const known = PRACTICE_KINDS.find((value) => value === kind);
  return known === undefined ? <NotFoundPage /> : <Practice key={known} kind={known} />;
}
