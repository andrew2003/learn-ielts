import { Button, TextField } from "@learn-ielts/ui";
import { useId, useRef, useState } from "react";
import type { SyntheticEvent } from "react";
import { useTranslation } from "react-i18next";

import type { GrammarAnswerValue, GrammarExercise } from "../../../api/grammar";
import { useNumberKeys } from "./keys";

export interface KindProps {
  exercise: GrammarExercise;
  /** True after an answer, and while one is on its way. */
  locked: boolean;
  /** What was answered before, when the page is opened again. */
  previous: GrammarAnswerValue | undefined;
  shortcuts: boolean;
  submit: (value: GrammarAnswerValue) => void;
}

export const TEXT_LIMIT = 1000;
export const BLANK = "___";

const asText = (value: GrammarAnswerValue | undefined): string =>
  value === undefined ? "" : Array.isArray(value) ? value.join(" ") : value;

function Check({ disabled }: { disabled: boolean }) {
  const { t } = useTranslation("grammar");
  return (
    <Button type="submit" disabled={disabled}>
      {t("exercise.check")}
    </Button>
  );
}

function useForm(locked: boolean, ready: boolean, send: () => void) {
  return (event: SyntheticEvent) => {
    event.preventDefault();
    if (!locked && ready) {
      send();
    }
  };
}

export function ChooseAnswer({ exercise, locked, previous, shortcuts, submit }: KindProps) {
  const { t } = useTranslation("grammar");
  const group = useId();
  const [picked, setPicked] = useState<string | null>(
    typeof previous === "string" ? previous : null,
  );
  const inputs = useRef<(HTMLInputElement | null)[]>([]);
  useNumberKeys(shortcuts && !locked, exercise.options.length, (index) => {
    setPicked(exercise.options[index] ?? null);
    inputs.current[index]?.focus();
  });
  const onSubmit = useForm(locked, picked !== null, () => {
    if (picked !== null) {
      submit(picked);
    }
  });
  return (
    <form onSubmit={onSubmit} className="grammar-stack">
      {exercise.text === null ? null : <p className="grammar-sentence">{exercise.text}</p>}
      <fieldset className="grammar-options" disabled={locked}>
        <legend className="ui-visually-hidden">{t("exercise.options")}</legend>
        {exercise.options.map((option, index) => (
          <label key={option} className="grammar-option">
            <input
              ref={(node) => {
                inputs.current[index] = node;
              }}
              type="radio"
              name={group}
              value={option}
              checked={picked === option}
              onChange={() => {
                setPicked(option);
              }}
            />
            <span>{option}</span>
          </label>
        ))}
      </fieldset>
      <Check disabled={locked || picked === null} />
    </form>
  );
}

const inputProps = {
  maxLength: TEXT_LIMIT,
  autoComplete: "off",
  spellCheck: false,
  autoCapitalize: "off",
  inputMode: "text",
} as const;

/** One gap in a sentence: the field takes its place. */
export function GapKind({ exercise, locked, previous, submit }: KindProps) {
  const { t } = useTranslation("grammar");
  const [value, setValue] = useState(asText(previous));
  const onSubmit = useForm(locked, value.trim() !== "", () => {
    submit(value.trim());
  });
  const [before, ...after] = (exercise.text ?? "").split(BLANK);
  const field = (
    <input
      {...inputProps}
      className="grammar-gap"
      aria-label={t("exercise.gap")}
      value={value}
      disabled={locked}
      onChange={(event) => {
        setValue(event.target.value);
      }}
    />
  );
  return (
    <form onSubmit={onSubmit} className="grammar-stack">
      <p className="grammar-sentence">
        {before}
        {field}
        {after.join(BLANK)}
      </p>
      <Check disabled={locked || value.trim() === ""} />
    </form>
  );
}

/** A sentence to read and a field to type the new sentence in. */
export function SentenceKind({ exercise, locked, previous, submit }: KindProps) {
  const { t } = useTranslation("grammar");
  const fix = exercise.kind === "fix_error";
  const original = exercise.text ?? "";
  const [value, setValue] = useState(
    previous === undefined ? (fix ? original : "") : asText(previous),
  );
  const onSubmit = useForm(locked, value.trim() !== "", () => {
    submit(value.trim());
  });
  const lines = (exercise.text ?? "").split("\n").filter((line) => line.trim() !== "");
  return (
    <form onSubmit={onSubmit} className="grammar-stack">
      {fix || lines.length === 0 ? null : (
        <ul className="grammar-sources">
          {lines.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
      <TextField
        {...inputProps}
        label={t(fix ? "exercise.fixLabel" : `exercise.${exercise.kind}Label`)}
        value={value}
        disabled={locked}
        onChange={(event) => {
          setValue(event.target.value);
        }}
      />
      <div className="grammar-row">
        <Check disabled={locked || value.trim() === ""} />
        {fix ? (
          <Button
            variant="secondary"
            disabled={locked}
            onClick={() => {
              setValue(original);
            }}
          >
            {t("exercise.reset")}
          </Button>
        ) : null}
      </div>
    </form>
  );
}

/** Pieces are chosen by position, so a repeated word is two different pieces. */
export function Reorder({ exercise, locked, previous, shortcuts, submit }: KindProps) {
  const { t } = useTranslation("grammar");
  const pieces = exercise.pieces;
  const [chosen, setChosen] = useState<number[]>([]);
  const sources = useRef<(HTMLButtonElement | null)[]>([]);
  const toggle = (index: number) => {
    if (locked) {
      return;
    }
    setChosen((now) => (now.includes(index) ? now.filter((i) => i !== index) : [...now, index]));
  };
  const send = () => {
    submit(chosen.map((i) => pieces[i] ?? ""));
  };
  useNumberKeys(shortcuts && !locked, pieces.length, toggle, () => {
    if (chosen.length > 0) {
      send();
    }
  });
  const onSubmit = useForm(locked, chosen.length > 0, send);
  const shown =
    locked && chosen.length === 0 && Array.isArray(previous)
      ? previous
      : chosen.map((i) => pieces[i] ?? "");
  return (
    <form
      onSubmit={onSubmit}
      className="grammar-stack"
      onKeyDown={(event) => {
        if (event.key === "Backspace" && !locked && !(event.target instanceof HTMLInputElement)) {
          event.preventDefault();
          setChosen((now) => now.slice(0, -1));
        }
      }}
    >
      <div className="grammar-answer-line" role="group" aria-label={t("exercise.answerLine")}>
        {shown.length === 0 ? (
          <span className="grammar-muted">{t("exercise.emptyLine")}</span>
        ) : null}
        {chosen.map((index) => (
          <button
            key={index}
            type="button"
            className="grammar-piece grammar-piece--chosen"
            disabled={locked}
            aria-label={t("exercise.remove", { piece: pieces[index] ?? "" })}
            onClick={() => {
              toggle(index);
              sources.current[index]?.focus();
            }}
          >
            {pieces[index]}
          </button>
        ))}
        {chosen.length === 0 && locked ? shown.join(" ") : null}
      </div>
      <ul className="grammar-pieces">
        {pieces.map((piece, index) => (
          <li key={`${String(index)}-${piece}`}>
            <button
              ref={(node) => {
                sources.current[index] = node;
              }}
              type="button"
              className="grammar-piece"
              aria-pressed={chosen.includes(index)}
              disabled={locked}
              onClick={() => {
                toggle(index);
              }}
            >
              {piece}
            </button>
          </li>
        ))}
      </ul>
      <div className="grammar-row">
        <Check disabled={locked || chosen.length === 0} />
        <Button
          variant="secondary"
          disabled={locked || chosen.length === 0}
          onClick={() => {
            setChosen([]);
          }}
        >
          {t("exercise.clear")}
        </Button>
      </div>
    </form>
  );
}
