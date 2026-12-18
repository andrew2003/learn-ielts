import { Button, CheckboxField, Notice, SelectField, TextField } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../api/context";
import { uuidv7 } from "../../api/uuid";
import type { CauseSuggestion, DiagnosisPrompt } from "../../api/learning";
import type { AttemptResult } from "../../api/practice";
import { ProblemState } from "./ProblemState";
import type { FactsEvent, FactsState } from "./diagnosis-state";
import { toFacts } from "./diagnosis-state";
import { TRANSCRIPT_AFTER_OPTIONS, effectiveTranscriptAfter, writeTranscriptAfter } from "./prefs";
import type { TranscriptAfter } from "./prefs";
import { useAccountSettings, useSaveSettings } from "../settings/queries";
import { useSegmentPlayer } from "../listening/player/use-segment-player";
import { useSectionTranscript } from "../listening/transcript/use-section-transcript";

export type ResultRow = AttemptResult["questions"][number];
type Dispatch = (event: FactsEvent) => void;

/** The nine causes a learner may choose for a Listening mistake. */
export const LISTENING_CAUSES = [
  "NOT_HEARD",
  "TOO_FAST",
  "UNKNOWN_WORD",
  "SPELLING",
  "TRAP",
  "NOT_IN_TIME",
  "CARELESS",
  "NEEDS_CHECK",
  "OTHER",
] as const;

export interface FixChoice {
  kind: "dictation" | "shadowing" | "drill" | "none";
  state: "later" | "now";
}
const FIX_KINDS: FixChoice["kind"][] = ["dictation", "shadowing", "drill", "none"];
const FIX_STATES: FixChoice["state"][] = ["later", "now"];

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];

const givenText = (row: ResultRow): string =>
  Array.isArray(row.given) ? row.given.join(", ") : (row.given ?? "");

export interface LookStepProps {
  rows: ResultRow[];
  prompt: DiagnosisPrompt;
  facts: FactsState;
  dispatch: Dispatch;
  excluded: boolean;
}

export function LookStep({ rows, prompt, facts, dispatch, excluded }: LookStepProps) {
  const { t } = useTranslation("diagnosis");
  const blank = rows.every((row) => givenText(row) === "");
  return (
    <div className="diagnosis-step">
      {rows.map((row) => (
        <section key={row.question_id} aria-label={t("look.question", { number: row.number })}>
          <h2>{t("look.question", { number: row.number })}</h2>
          <p>
            {t("look.yours")}{" "}
            <strong>{givenText(row) === "" ? t("look.none") : givenText(row)}</strong>
          </p>
          <p>
            {t("look.right")} <strong>{row.accepted.join(" / ")}</strong>
          </p>
        </section>
      ))}
      {blank && prompt.first_suggestion.ask_blank_reason ? (
        <fieldset>
          <legend>{t("look.blankAsk")}</legend>
          {(["NOT_IN_TIME", "DID_NOT_KNOW"] as const).map((reason) => (
            <label key={reason} className="diagnosis-step__row">
              <input
                type="radio"
                name="blank-reason"
                checked={facts.blankReason === reason}
                onChange={() => {
                  dispatch({ type: "blank", reason });
                }}
              />
              {t(`look.blank.${reason}`)}
            </label>
          ))}
        </fieldset>
      ) : null}
      <CheckboxField
        label={t("look.guessed")}
        checked={facts.guessed}
        onChange={(event) => {
          dispatch({ type: "guessed", guessed: event.target.checked });
        }}
      />
      {excluded ? <Notice kind="info">{t("look.excluded")}</Notice> : null}
    </div>
  );
}

export interface KeywordsStepProps {
  words: string[];
  facts: FactsState;
  dispatch: Dispatch;
  addWords: boolean;
  onAddWords: (add: boolean) => void;
  onDone: () => void;
  onBack: () => void;
}

export function KeywordsStep({
  words,
  facts,
  dispatch,
  addWords,
  onAddWords,
  onDone,
  onBack,
}: KeywordsStepProps) {
  const { t } = useTranslation("diagnosis");
  const [index, setIndex] = useState(0);
  const word = words[index];
  if (word === undefined) {
    return null;
  }
  const answer = (known: boolean | null) => {
    dispatch({ type: "know", word, known });
    if (index + 1 >= words.length) {
      onDone();
    } else {
      setIndex(index + 1);
    }
  };
  return (
    <div className="diagnosis-step">
      <p>{t("keywords.progress", { current: index + 1, total: words.length })}</p>
      <p>
        {t("keywords.ask")} <strong lang="en">{word}</strong>
      </p>
      {facts.known[word] === undefined ? null : <p>{t("keywords.answered")}</p>}
      <CheckboxField
        label={t("keywords.add")}
        checked={addWords}
        onChange={(event) => {
          onAddWords(event.target.checked);
        }}
      />
      <div className="diagnosis-nav">
        <Button
          onClick={() => {
            answer(true);
          }}
        >
          {t("keywords.yes")}
        </Button>
        <Button
          onClick={() => {
            answer(false);
          }}
        >
          {t("keywords.no")}
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            answer(null);
          }}
        >
          {t("keywords.unsure")}
        </Button>
      </div>
      <Button
        variant="secondary"
        onClick={() => {
          if (index === 0) {
            onBack();
          } else {
            setIndex(index - 1);
          }
        }}
      >
        {t("back")}
      </Button>
    </div>
  );
}

export interface ListenStepProps {
  sectionId: string;
  prompt: DiagnosisPrompt;
  facts: FactsState;
  dispatch: Dispatch;
  attemptId: string;
}

export function ListenStep({ sectionId, prompt, facts, dispatch, attemptId }: ListenStepProps) {
  const { t } = useTranslation("diagnosis");
  const transcript = useSectionTranscript(sectionId);
  const account = useAccountSettings();
  const save = useSaveSettings();
  const [chosen, setChosen] = useState<TranscriptAfter | null>(null);
  const after = chosen ?? effectiveTranscriptAfter(account.data?.data.transcript_after_replays);
  const links = useMemo(
    () => transcript.data?.audio.map((entry) => ({ part: entry.part, url: entry.url })),
    [transcript.data],
  );
  const { player } = useSegmentPlayer({
    links,
    refetchLinks: async () => {
      const fresh = await transcript.refetch();
      return fresh.data?.audio.map((entry) => ({ part: entry.part, url: entry.url }));
    },
  });
  const evidence = prompt.evidence;
  const shown = facts.transcriptShownAfter !== null;
  useEffect(() => {
    if (!shown && after !== "never" && facts.replays >= after) {
      dispatch({ type: "shown" });
    }
  }, [shown, after, facts.replays, dispatch]);
  if (transcript.isError) {
    return (
      <ProblemState
        error={transcript.error}
        attemptId={attemptId}
        onRetry={() => {
          void transcript.refetch();
        }}
      />
    );
  }
  const playable =
    evidence !== undefined && evidence.start_ms !== undefined && evidence.end_ms !== undefined;
  return (
    <div className="diagnosis-step">
      <p>{t("listen.lead")}</p>
      <div className="diagnosis-step__row">
        <Button
          disabled={!playable || links === undefined}
          onClick={() => {
            if (evidence?.start_ms === undefined || evidence.end_ms === undefined) {
              return;
            }
            dispatch({ type: "replayed" });
            void player.playSegment({
              part: evidence.part,
              startMs: evidence.start_ms,
              endMs: evidence.end_ms,
            });
          }}
        >
          {facts.replays === 0 ? t("listen.play") : t("listen.again")}
        </Button>
        <span role="status">{t("listen.count", { count: facts.replays })}</span>
        <SelectField
          label={t("listen.speed")}
          value={String(facts.speed)}
          onChange={(event) => {
            const speed = Number(event.target.value);
            player.setRate(speed);
            dispatch({ type: "speed", speed });
          }}
        >
          {SPEEDS.map((speed) => (
            <option key={speed} value={speed}>
              {t("listen.speedOption", { speed })}
            </option>
          ))}
        </SelectField>
        <SelectField
          label={t("listen.transcriptAfter")}
          value={String(after)}
          onChange={(event) => {
            const value = event.target.value;
            const next = TRANSCRIPT_AFTER_OPTIONS.find((option) => String(option) === value);
            if (next !== undefined) {
              setChosen(next);
              writeTranscriptAfter(next);
              if (next !== "never") {
                void save({ transcript_after_replays: next }, { rollback: false });
              }
            }
          }}
        >
          {TRANSCRIPT_AFTER_OPTIONS.map((option) => (
            <option key={option} value={String(option)}>
              {option === "never" ? t("listen.never") : t("listen.afterOption", { count: option })}
            </option>
          ))}
        </SelectField>
      </div>
      {shown && evidence !== undefined ? (
        <blockquote lang="en" aria-label={t("listen.transcript")}>
          {evidence.text}
        </blockquote>
      ) : (
        <Button
          variant="secondary"
          onClick={() => {
            dispatch({ type: "shown" });
          }}
        >
          {t("listen.showNow")}
        </Button>
      )}
      <TextField
        label={t("listen.answerAgain")}
        value={facts.answer}
        onChange={(event) => {
          dispatch({ type: "answered", text: event.target.value });
        }}
        autoComplete="off"
      />
    </div>
  );
}

export function useCauseSuggestion(
  attemptId: string,
  questionId: string,
  fallback: CauseSuggestion | undefined,
  facts: FactsState,
  keywords: string[],
  enabled: boolean,
) {
  const api = useApi();
  const body = toFacts(facts, keywords);
  const query = useQuery({
    queryKey: ["diagnosis-suggestion", attemptId, questionId, JSON.stringify(body)],
    queryFn: () => api.suggestDiagnosisCause(attemptId, questionId, body, uuidv7()),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
    retry: false,
    enabled,
  });
  const result = query.data ?? (query.isError ? fallback : undefined);
  return { query, result };
}

export type CauseSuggestionState = ReturnType<typeof useCauseSuggestion>;

export interface CauseStepProps {
  attemptId: string;
  suggestion: CauseSuggestionState;
  selected: string | null;
  onChoose: (cause: string) => void;
  fix: FixChoice;
  onFix: (fix: FixChoice) => void;
}

export function CauseStep(props: CauseStepProps) {
  const { t } = useTranslation("diagnosis");
  const { query, result } = props.suggestion;
  const suggested = result?.suggestion ?? null;
  const selected = props.selected;
  return (
    <div className="diagnosis-step">
      {query.isPending ? <p role="status">{t("cause.thinking")}</p> : null}
      {query.isError ? (
        <ProblemState
          error={query.error}
          attemptId={props.attemptId}
          onRetry={() => {
            void query.refetch();
          }}
        />
      ) : null}
      {result?.excluded === undefined || result.excluded === null ? null : (
        <Notice kind="info">{t("look.excluded")}</Notice>
      )}
      {suggested === null ? null : (
        <p>
          {t(`why.${suggested.why}`)}{" "}
          <span>{t("cause.confidence", { level: t(`confidence.${suggested.confidence}`) })}</span>
        </p>
      )}
      <fieldset>
        <legend>{t("cause.choose")}</legend>
        {LISTENING_CAUSES.map((cause) => (
          <label key={cause} className="diagnosis-step__row">
            <input
              type="radio"
              name="final-cause"
              checked={selected === cause}
              onChange={() => {
                props.onChoose(cause);
              }}
            />
            {t(`cause.${cause}`)}
            {suggested?.cause === cause ? <strong> {t("cause.suggested")}</strong> : null}
          </label>
        ))}
      </fieldset>
      <fieldset>
        <legend>{t("fix.legend")}</legend>
        <SelectField
          label={t("fix.kind")}
          value={props.fix.kind}
          onChange={(event) => {
            const kind = FIX_KINDS.find((entry) => entry === event.target.value);
            if (kind !== undefined) {
              props.onFix({ ...props.fix, kind });
            }
          }}
        >
          {FIX_KINDS.map((kind) => (
            <option key={kind} value={kind}>
              {t(`fix.kinds.${kind}`)}
            </option>
          ))}
        </SelectField>
        <SelectField
          label={t("fix.state")}
          value={props.fix.state}
          disabled={props.fix.kind === "none"}
          onChange={(event) => {
            const state = FIX_STATES.find((entry) => entry === event.target.value);
            if (state !== undefined) {
              props.onFix({ ...props.fix, state });
            }
          }}
        >
          {FIX_STATES.map((state) => (
            <option key={state} value={state}>
              {t(`fix.states.${state}`)}
            </option>
          ))}
        </SelectField>
      </fieldset>
    </div>
  );
}
