import {
  Button,
  CheckboxField,
  Icon,
  Notice,
  SegmentedControl,
  SelectField,
  TextField,
  VisuallyHidden,
} from "@learn-ielts/ui";
import type { IconName } from "@learn-ielts/ui";
import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../../api/context";
import { ApiError, NetworkError } from "../../../api/errors";
import type {
  DictationLevel,
  DictationSaved,
  SaveDictationRequest,
  TranscriptSentence,
} from "../../../api/learning";
import { uuidv7 } from "../../../api/uuid";
import { deviceStorage } from "../../../app/preferences";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import type { SegmentPlayer } from "../player/segment-player";
import { hiddenIndexes, splitWords } from "./blanks";
import { LEVELS } from "./level-store";
import type { LevelNote } from "./level-store";
import { MAX_INPUT, enqueue } from "./queue";
import { scoreDictation } from "./score";
import type { DictationResult, MarkKind } from "./score";

const RATES = [0.5, 0.75, 1, 1.25, 1.5, 2] as const;
const MAX_HINTS = 3;
const LEVEL_KEYS = {
  words: "dictation.levelWords",
  half: "dictation.levelHalf",
  full: "dictation.levelFull",
} as const;
const HINT_KEYS = {
  1: "dictation.hintFirst",
  2: "dictation.hintLength",
  3: "dictation.hintWord",
} as const;
const MARK_ICONS: Record<MarkKind, IconName> = {
  correct: "success",
  missing: "error",
  extra: "error",
  misspelled: "warning",
  wrong_form: "warning",
};

export interface DictationPracticeProps {
  sectionId: string;
  userId: string;
  sentence: TranscriptSentence;
  level: DictationLevel;
  note: LevelNote | null;
  player: SegmentPlayer;
  playing: boolean;
  isLast: boolean;
  onChoose: (level: DictationLevel) => void;
  onUndo: (note: LevelNote) => void;
  onSaved: (saved: DictationSaved) => void;
  onNext: () => void;
  onBack: () => void;
}

function plain(word: string): string {
  return word.toLowerCase().replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
}

function hintText(kind: 1 | 2 | 3, word: string): string {
  if (kind === 1) {
    return `${word.slice(0, 1)}…`;
  }
  return kind === 2 ? Array.from(word, () => "·").join(" ") : word;
}

/** The hint reached so far for the words the learner has to type; each step shows more. */
function Hints({ words, used }: { words: string[]; used: number }) {
  const { t } = useTranslation("listening");
  if (used === 0) {
    return null;
  }
  const kind = Math.min(used, MAX_HINTS) as 1 | 2 | 3;
  const value = words
    .map(plain)
    .filter((word) => word !== "")
    .map((word) => hintText(kind, word))
    .join(" | ");
  return (
    <p className="dictation-hint" role="status" aria-label={t("dictation.hint", { used })}>
      {t(HINT_KEYS[kind], { value })}
    </p>
  );
}

export function DictationPractice({
  sectionId,
  userId,
  sentence,
  level,
  note,
  player,
  playing,
  isLast,
  onChoose,
  onUndo,
  onSaved,
  onNext,
  onBack,
}: DictationPracticeProps) {
  const { t } = useTranslation("listening");
  const api = useApi();
  const online = useOnlineStatus();
  const [typed, setTyped] = useState("");
  const [checked, setChecked] = useState<{
    level: DictationLevel;
    result: DictationResult;
  } | null>(null);
  const [hints, setHints] = useState(0);
  const [loop, setLoop] = useState(false);
  const [rate, setRate] = useState(1);
  const [saveState, setSaveState] = useState<"idle" | "saving" | "saved" | "queued">("idle");
  const [saveError, setSaveError] = useState<unknown>(null);
  const opId = useRef(uuidv7());
  const key = useRef(uuidv7());
  const started = useRef(Date.now());
  const words = useMemo(() => splitWords(sentence.text), [sentence.text]);
  // The sentence keeps the level it was checked at, even when a save moves the default level.
  const shownLevel = checked?.level ?? level;
  const result = checked?.result ?? null;
  const hidden = useMemo(() => new Set(hiddenIndexes(words, shownLevel)), [words, shownLevel]);
  const hiddenWords = useMemo(
    () => words.filter((_word, index) => hidden.has(index)),
    [words, hidden],
  );
  const done = hints >= MAX_HINTS;
  const locked = result !== null;

  const segment = () => ({
    part: sentence.part,
    startMs: sentence.start_ms,
    endMs: sentence.end_ms,
  });
  const play = () => {
    if (playing) {
      player.pause();
      return;
    }
    void player.playSegment(segment(), { loop });
  };

  const check = () => {
    setChecked({ level: shownLevel, result: scoreDictation(sentence.text, typed, shownLevel) });
  };

  // A new level starts the sentence again: no old marks, hints or save are kept.
  const restart = (choose: () => void) => {
    setChecked(null);
    setHints(0);
    setSaveState("idle");
    setSaveError(null);
    opId.current = uuidv7();
    key.current = uuidv7();
    started.current = Date.now();
    choose();
  };

  const save = async () => {
    if (checked === null) {
      return;
    }
    const body: SaveDictationRequest = {
      op_id: opId.current,
      section_id: sectionId,
      sentence_id: sentence.id,
      level: checked.level,
      input: typed.slice(0, MAX_INPUT),
      score: checked.result.score,
      hints_used: hints,
      duration_ms: Math.max(0, Date.now() - started.current),
    };
    setSaveState("saving");
    setSaveError(null);
    try {
      const saved = await api.saveDictation(body, key.current);
      setSaveState("saved");
      onSaved(saved);
    } catch (error) {
      if (error instanceof NetworkError || !navigator.onLine) {
        enqueue(deviceStorage(), userId, { key: key.current, body });
        setSaveState("queued");
        return;
      }
      setSaveState("idle");
      setSaveError(error instanceof ApiError || error instanceof Error ? error : new Error());
    }
  };

  const finished = saveState === "saved" || saveState === "queued";
  const noteText =
    note === null
      ? null
      : t(note.change === "raise" ? "dictation.levelRaised" : "dictation.levelLowered", {
          level: t(LEVEL_KEYS[note.level]),
        });

  return (
    <div className="dictation-practice">
      <p>
        <Button variant="secondary" onClick={onBack}>
          {t("dictation.backToList")}
        </Button>
      </p>
      <SegmentedControl
        name="dictation-level"
        label={t("dictation.level")}
        value={level}
        onChange={(next) => {
          restart(() => {
            onChoose(next);
          });
        }}
        options={LEVELS.map((value) => ({ value, label: t(LEVEL_KEYS[value]) }))}
      />
      {note !== null ? (
        <Notice kind="info">
          <span role="status">{noteText}</span>{" "}
          <Button
            variant="secondary"
            onClick={() => {
              restart(() => {
                onUndo(note);
              });
            }}
          >
            {t("dictation.undo")}
          </Button>
        </Notice>
      ) : null}
      {shownLevel === "full" ? (
        <p>{t("dictation.fullPrompt")}</p>
      ) : (
        <p className="dictation-text" lang="en">
          {words.map((word, index) => (
            <span key={`${String(index)}-${word}`}>
              {hidden.has(index) ? (
                <span className="dictation-blank">
                  <VisuallyHidden>{t("dictation.blank")}</VisuallyHidden>
                  <span aria-hidden="true">{"_".repeat(3)}</span>
                </span>
              ) : (
                word
              )}{" "}
            </span>
          ))}
        </p>
      )}
      <div className="dictation-controls">
        <Button onClick={play}>{playing ? t("dictation.pause") : t("dictation.play")}</Button>
        <CheckboxField
          label={t("dictation.repeat")}
          checked={loop}
          onChange={(event) => {
            setLoop(event.target.checked);
            if (playing) {
              void player.playSegment(segment(), { loop: event.target.checked });
            }
          }}
        />
        <SelectField
          label={t("dictation.speed")}
          value={String(rate)}
          onChange={(event) => {
            const next = Number(event.target.value);
            setRate(next);
            player.setRate(next);
          }}
        >
          {RATES.map((value) => (
            <option key={value} value={String(value)}>
              {`${String(value)}×`}
            </option>
          ))}
        </SelectField>
      </div>
      <TextField
        label={shownLevel === "full" ? t("dictation.typeFull") : t("dictation.typeWords")}
        hint={t("dictation.hintInput", { count: hidden.size })}
        value={typed}
        readOnly={locked}
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        lang="en"
        onChange={(event) => {
          setTyped(event.target.value);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !locked) {
            check();
          }
        }}
      />
      <Hints words={hiddenWords} used={hints} />
      {done ? <p role="status">{t("dictation.hintsDone")}</p> : null}
      {!done && !locked ? (
        <p>
          <Button
            variant="secondary"
            onClick={() => {
              setHints((n) => n + 1);
            }}
          >
            {t("dictation.hintButton", { used: hints })}
          </Button>
        </p>
      ) : null}
      {result === null ? (
        <p>
          <Button onClick={check}>{t("dictation.check")}</Button>
        </p>
      ) : (
        <section
          aria-label={t("dictation.checked", {
            correct: result.score.correct,
            total: result.score.total,
          })}
        >
          <p role="status">
            {t("dictation.checked", { correct: result.score.correct, total: result.score.total })}
          </p>
          <ul className="dictation-marks">
            {result.marks.map((mark, index) => (
              <li key={`${mark.kind}-${String(index)}`} className="dictation-mark">
                <Icon name={MARK_ICONS[mark.kind]} />
                <span>
                  {t("dictation.mark", {
                    kind: t(`dictation.kind.${mark.kind}`),
                    detail: [mark.expected, mark.typed]
                      .filter((part) => part !== undefined)
                      .join(" → "),
                  })}
                </span>
              </li>
            ))}
          </ul>
          {!finished ? (
            <p>
              <Button loading={saveState === "saving"} onClick={() => void save()}>
                {t("dictation.save")}
              </Button>
            </p>
          ) : (
            <p role="status">
              {saveState === "queued" ? t("dictation.queued") : t("dictation.saved")}
            </p>
          )}
          {saveError !== null ? <QueryError error={saveError} onRetry={() => void save()} /> : null}
          {finished ? (
            isLast ? (
              <p>{t("dictation.last")}</p>
            ) : (
              <p>
                <Button onClick={onNext}>{t("dictation.next")}</Button>
              </p>
            )
          ) : null}
        </section>
      )}
      {!online && !finished ? <p>{t("dictation.offline")}</p> : null}
    </div>
  );
}
