import { useRef } from "react";
import type { KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

export interface BarQuestion {
  id: string;
  number: number;
  part: number;
}

export interface QuestionBarProps {
  parts: number[];
  currentPart: number;
  onPart: (part: number) => void;
  questions: BarQuestion[];
  answered: ReadonlySet<string>;
  currentNumber: number | null;
  onSelect: (number: number) => void;
}

export function QuestionBar({
  parts,
  currentPart,
  onPart,
  questions,
  answered,
  currentNumber,
  onSelect,
}: QuestionBarProps) {
  const { t } = useTranslation("room");
  const buttons = useRef(new Map<number, HTMLButtonElement>());
  const tabStop = currentNumber ?? questions[0]?.number ?? null;

  const move = (event: KeyboardEvent<HTMLButtonElement>, number: number) => {
    const order = questions.map((q) => q.number);
    const at = order.indexOf(number);
    const target =
      event.key === "ArrowRight" || event.key === "ArrowDown"
        ? order[Math.min(at + 1, order.length - 1)]
        : event.key === "ArrowLeft" || event.key === "ArrowUp"
          ? order[Math.max(at - 1, 0)]
          : event.key === "Home"
            ? order[0]
            : event.key === "End"
              ? order[order.length - 1]
              : undefined;
    if (target !== undefined) {
      event.preventDefault();
      buttons.current.get(target)?.focus();
    }
  };

  return (
    <div className="room-bar">
      <div className="room-bar__parts" role="group" aria-label={t("bar.parts")}>
        {parts.map((part) => (
          <button
            key={part}
            type="button"
            className="room-bar__part"
            aria-current={part === currentPart ? "true" : undefined}
            onClick={() => {
              onPart(part);
            }}
          >
            {t("bar.part", { part })}
          </button>
        ))}
      </div>
      <div className="room-bar__numbers" role="group" aria-label={t("bar.label")}>
        {questions.map((question) => {
          const done = answered.has(question.id);
          return (
            <button
              key={question.id}
              ref={(node) => {
                if (node === null) {
                  buttons.current.delete(question.number);
                } else {
                  buttons.current.set(question.number, node);
                }
              }}
              type="button"
              className="room-bar__number"
              data-answered={done ? "true" : undefined}
              data-part={question.part === currentPart ? "current" : undefined}
              aria-current={question.number === currentNumber ? "true" : undefined}
              aria-label={
                done
                  ? t("bar.answered", { number: question.number })
                  : t("bar.question", { number: question.number })
              }
              tabIndex={question.number === tabStop ? 0 : -1}
              onClick={() => {
                onSelect(question.number);
              }}
              onKeyDown={(event) => {
                move(event, question.number);
              }}
            >
              {question.number}
            </button>
          );
        })}
      </div>
    </div>
  );
}
