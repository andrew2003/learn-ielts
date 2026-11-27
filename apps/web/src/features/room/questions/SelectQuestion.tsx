import { useId } from "react";
import { useTranslation } from "react-i18next";

import type { ChoiceOption } from "./choice-model";

export interface SelectQuestionProps {
  id: string;
  number: number;
  prompt: string;
  options: ChoiceOption[];
  value: string | null;
  readOnly: boolean;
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
          <span id={promptId}>{prompt}</span>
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
