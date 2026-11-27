import { Button } from "@learn-ielts/ui";
import { useId } from "react";
import { useTranslation } from "react-i18next";

import { HighlightedPrompt } from "../annotations/HighlightedPrompt";
import type { Span } from "../annotations/model";
import type { ChoiceOption } from "./choice-model";

export interface ChoiceQuestionProps {
  id: string;
  number: number;
  prompt: string;
  options: ChoiceOption[];
  value: string | null;
  readOnly: boolean;
  highlights?: readonly Span[];
  firstRef: (node: HTMLElement | null) => void;
  onChange: (value: string | null) => void;
  onCommit: () => void;
}

export function ChoiceQuestion({
  id,
  number,
  prompt,
  options,
  value,
  readOnly,
  highlights = [],
  firstRef,
  onChange,
  onCommit,
}: ChoiceQuestionProps) {
  const { t } = useTranslation("room");
  const base = useId();
  const legendId = `${base}-legend`;
  const focusAt = Math.max(
    options.findIndex((option) => option.letter === value),
    0,
  );
  return (
    <fieldset
      className="room-question room-choice"
      data-question={id}
      data-number={number}
      aria-labelledby={legendId}
    >
      <legend id={legendId} className="room-choice__legend">
        <span className="room-question__number" aria-hidden="true">
          {number}
        </span>
        <span className="ui-visually-hidden">{t("choice.number", { number })} </span>
        <span data-prompt data-question={id}>
          <HighlightedPrompt prompt={prompt} highlights={highlights} />
        </span>
      </legend>
      <div className="room-choice__options">
        {options.map((option, index) => {
          const inputId = `${base}-${String(index)}`;
          return (
            <div key={option.letter} className="room-choice__option">
              <input
                ref={index === focusAt ? firstRef : undefined}
                id={inputId}
                type="radio"
                name={`${base}-group`}
                value={option.letter}
                checked={value === option.letter}
                disabled={readOnly}
                onChange={() => {
                  onChange(option.letter);
                  onCommit();
                }}
              />
              <label htmlFor={inputId}>
                <strong>{option.letter}</strong> {option.text}
              </label>
            </div>
          );
        })}
      </div>
      <Button
        variant="secondary"
        disabled={readOnly || value === null}
        onClick={() => {
          onChange(null);
          onCommit();
        }}
      >
        {t("choice.clear")}
      </Button>
    </fieldset>
  );
}
