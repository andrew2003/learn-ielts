import { useId } from "react";
import { useTranslation } from "react-i18next";

import { HighlightedPrompt } from "../annotations/HighlightedPrompt";
import type { Span } from "../annotations/model";
import type { ChoiceOption } from "./choice-model";

export interface SelectQuestionProps {
  id: string;
  number: number;
  prompt: string;
  options: ChoiceOption[];
  value: string | null;
  readOnly: boolean;
  highlights?: readonly Span[];
  selectRef: (node: HTMLElement | null) => void;
  onChange: (value: string | null) => void;
  onCommit: () => void;
}

export function SelectQuestion({
  id,
  number,
  prompt,
  options,
  value,
  readOnly,
  highlights = [],
  selectRef,
  onChange,
  onCommit,
}: SelectQuestionProps) {
  const { t } = useTranslation("room");
  const base = useId();
  const numberId = `${base}-number`;
  const promptId = `${base}-prompt`;
  return (
    <div className="room-question" data-question={id} data-number={number}>
      <span className="room-question__number" aria-hidden="true">
        {number}
      </span>
      <div className="room-question__body">
        <p className="room-question__line">
          <span id={numberId} className="ui-visually-hidden">
            {t("choice.number", { number })}
          </span>
          <span id={promptId} data-prompt data-question={id}>
            <HighlightedPrompt prompt={prompt} highlights={highlights} />
          </span>
          <select
            ref={selectRef}
            className="room-question__select"
            aria-labelledby={`${numberId} ${promptId}`}
            value={value ?? ""}
            disabled={readOnly}
            onChange={(event) => {
              onChange(event.target.value === "" ? null : event.target.value);
              onCommit();
            }}
          >
            <option value="">{t("matching.choose")}</option>
            {options.map((option) => (
              <option key={option.letter} value={option.letter}>
                {`${option.letter}  ${option.text}`}
              </option>
            ))}
          </select>
        </p>
      </div>
    </div>
  );
}
