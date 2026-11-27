import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { HighlightedPrompt } from "../annotations/HighlightedPrompt";
import type { Span } from "../annotations/model";
import type { ChoiceOption } from "./choice-model";

export interface ChoiceManyBlockProps {
  /** Id of the first question of the block: the highlights belong to it. */
  id: string;
  from: number;
  to: number;
  prompt: string;
  options: ChoiceOption[];
  picks: string[];
  readOnly: boolean;
  highlights?: readonly Span[];
  firstRef: (node: HTMLElement | null) => void;
  onChange: (letters: string[]) => void;
  onCommit: () => void;
}

export function ChoiceManyBlock({
  id,
  from,
  to,
  prompt,
  options,
  picks,
  readOnly,
  highlights = [],
  firstRef,
  onChange,
  onCommit,
}: ChoiceManyBlockProps) {
  const { t } = useTranslation("room");
  const base = useId();
  const legendId = `${base}-legend`;
  const promptId = `${base}-prompt`;
  const count = to - from + 1;
  const [reminder, setReminder] = useState(false);

  const toggle = (letter: string, checked: boolean) => {
    if (checked) {
      if (picks.length >= count) {
        setReminder(true);
        return;
      }
      onChange([...picks, letter]);
    } else {
      onChange(picks.filter((picked) => picked !== letter));
    }
    setReminder(false);
    onCommit();
  };

  return (
    <fieldset
      className="room-question room-choice"
      data-number={from}
      data-numbers={`${String(from)}-${String(to)}`}
      aria-labelledby={legendId}
      aria-describedby={promptId}
    >
      <legend id={legendId} className="room-choice__legend">
        <span className="room-question__number" aria-hidden="true">
          {from === to ? from : `${String(from)}-${String(to)}`}
        </span>
        <span>{t("choice.manyLegend", { from, to, count })}</span>
      </legend>
      <p id={promptId} className="room-choice__prompt" data-prompt data-question={id}>
        <HighlightedPrompt prompt={prompt} highlights={highlights} />
      </p>
      <div className="room-choice__options">
        {options.map((option, index) => {
          const inputId = `${base}-${String(index)}`;
          return (
            <div key={option.letter} className="room-choice__option">
              <input
                ref={index === 0 ? firstRef : undefined}
                id={inputId}
                type="checkbox"
                value={option.letter}
                checked={picks.includes(option.letter)}
                disabled={readOnly}
                onChange={(event) => {
                  toggle(option.letter, event.target.checked);
                }}
              />
              <label htmlFor={inputId}>
                <strong>{option.letter}</strong> {option.text}
              </label>
            </div>
          );
        })}
      </div>
      <p role="status" className="room-choice__reminder">
        {reminder ? t("choice.limit", { count }) : ""}
      </p>
    </fieldset>
  );
}
