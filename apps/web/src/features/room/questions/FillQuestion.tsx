import { VisuallyHidden } from "@learn-ielts/ui";
import { useEffect, useId, useRef, useState } from "react";
import type { KeyboardEvent, Ref } from "react";
import { useTranslation } from "react-i18next";

import { countWords, splitPrompt } from "./split-prompt";

export interface FillQuestionProps {
  id: string;
  number: number;
  prompt: string;
  wordLimit: { words: number; numbers: number } | undefined;
  value: string;
  readOnly: boolean;
  inputRef: Ref<HTMLInputElement>;
  onChange: (value: string) => void;
  onCommit: () => void;
  onEnter: () => void;
}

export function FillQuestion({
  id,
  number,
  prompt,
  wordLimit,
  value,
  readOnly,
  inputRef,
  onChange,
  onCommit,
  onEnter,
}: FillQuestionProps) {
  const { t } = useTranslation("room");
  const base = useId();
  const parts = splitPrompt(prompt);
  const [text, setText] = useState(value);
  const composing = useRef(false);

  useEffect(() => {
    if (!composing.current) {
      setText(value);
    }
  }, [value]);

  const over = wordLimit !== undefined && countWords(text) > wordLimit.words;
  const hintId = `${base}-hint`;
  const warnId = `${base}-warn`;
  const numberId = `${base}-number`;
  const beforeId = `${base}-before`;
  const afterId = `${base}-after`;
  const labelledBy = [numberId, parts.before.trim() === "" ? afterId : beforeId].join(" ");
  const describedBy = [wordLimit === undefined ? null : hintId, over ? warnId : null]
    .filter(Boolean)
    .join(" ");

  const handleKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter" && !composing.current && !event.nativeEvent.isComposing) {
      event.preventDefault();
      onCommit();
      onEnter();
    }
  };

  return (
    <div className="room-question" data-question={id} data-number={number}>
      <span className="room-question__number" aria-hidden="true">
        {number}
      </span>
      <div className="room-question__body">
        <p className="room-question__line">
          <VisuallyHidden>
            <span id={numberId}>{t("fill.number", { number })}</span>
          </VisuallyHidden>
          {parts.before === "" ? null : <span id={beforeId}>{parts.before}</span>}
          <input
            ref={inputRef}
            className="room-question__input"
            type="text"
            inputMode="text"
            enterKeyHint="next"
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            maxLength={200}
            value={text}
            readOnly={readOnly}
            aria-labelledby={labelledBy}
            aria-describedby={describedBy === "" ? undefined : describedBy}
            onChange={(event) => {
              setText(event.target.value);
              if (!composing.current) {
                onChange(event.target.value);
              }
            }}
            onCompositionStart={() => {
              composing.current = true;
            }}
            onCompositionEnd={(event) => {
              composing.current = false;
              onChange(event.currentTarget.value);
            }}
            onBlur={onCommit}
            onKeyDown={handleKey}
          />
          {parts.after === "" ? null : <span id={afterId}>{parts.after}</span>}
        </p>
        {wordLimit === undefined ? null : (
          <p id={hintId} className="room-question__hint">
            {t(wordLimit.numbers === 0 ? "fill.hintWords" : "fill.hint", {
              words:
                wordLimit.words === 1
                  ? t("fill.word", { count: wordLimit.words })
                  : t("fill.words", { count: wordLimit.words }),
              numbers:
                wordLimit.numbers === 1
                  ? t("fill.numberOne", { count: wordLimit.numbers })
                  : t("fill.numbers", { count: wordLimit.numbers }),
            })}
          </p>
        )}
        {over ? (
          <p id={warnId} className="room-question__warn">
            {t("fill.overLimit")}
          </p>
        ) : null}
      </div>
    </div>
  );
}
