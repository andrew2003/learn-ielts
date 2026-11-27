import { Notice } from "@learn-ielts/ui";
import { useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { AttemptContent, ResponseValue } from "../../api/practice";
import { FillQuestion } from "./questions/FillQuestion";
import { INSTRUCTION_TYPES, isFillType } from "./questions/registry";

type Question = AttemptContent["questions"][number];

export interface FocusRequest {
  number: number;
  nonce: number;
}

export interface PartViewProps {
  part: number;
  questions: Question[];
  values: Record<string, ResponseValue>;
  readOnly: boolean;
  focusRequest: FocusRequest | null;
  onAnswer: (questionId: string, value: string | null) => void;
  onCommit: (questionId: string) => void;
  onFocusNumber: (number: number) => void;
  /** Enter on the last input of the Part. */
  onNextPart: () => void;
}

interface Run {
  type: string;
  from: number;
  to: number;
}

function runsOf(questions: Question[]): Run[] {
  const runs: Run[] = [];
  for (const question of questions) {
    const last = runs.at(-1);
    if (last?.type === question.question_type) {
      last.to = question.number;
    } else {
      runs.push({ type: question.question_type, from: question.number, to: question.number });
    }
  }
  return runs;
}

export function PartView({
  part,
  questions,
  values,
  readOnly,
  focusRequest,
  onAnswer,
  onCommit,
  onFocusNumber,
  onNextPart,
}: PartViewProps) {
  const { t } = useTranslation("room");
  const ordered = useMemo(
    () => questions.filter((q) => q.part === part).sort((a, b) => a.number - b.number),
    [questions, part],
  );
  const inputs = useRef(new Map<number, HTMLInputElement>());
  const typed = ordered.filter((q) => isFillType(q.question_type));

  useEffect(() => {
    if (focusRequest !== null) {
      inputs.current.get(focusRequest.number)?.focus();
    }
  }, [focusRequest, ordered]);

  const goNext = (number: number) => {
    const at = typed.findIndex((q) => q.number === number);
    const next = typed[at + 1];
    if (next === undefined) {
      onNextPart();
    } else {
      inputs.current.get(next.number)?.focus();
    }
  };

  return (
    <section className="room-part" aria-labelledby={`room-part-${String(part)}`}>
      <h2 id={`room-part-${String(part)}`} className="room-part__heading">
        {t("part.heading", { part })}
      </h2>
      {ordered.length === 0 ? <p>{t("part.none")}</p> : null}
      <div className="room-part__body">
        <ul className="room-part__instructions">
          {runsOf(ordered).map((run) => (
            <li key={`${String(run.from)}-${run.type}`}>
              {t(
                INSTRUCTION_TYPES.has(run.type) ? `instructions.${run.type}` : "instructions.other",
                { from: run.from, to: run.to },
              )}
            </li>
          ))}
        </ul>
        <ol className="room-part__questions">
          {ordered.map((question) => {
            const raw = values[question.id];
            const value = typeof raw === "string" ? raw : "";
            return (
              <li key={question.id} className="room-part__item" value={question.number}>
                {isFillType(question.question_type) ? (
                  <div
                    onFocusCapture={() => {
                      onFocusNumber(question.number);
                    }}
                  >
                    <FillQuestion
                      id={question.id}
                      number={question.number}
                      prompt={question.prompt}
                      wordLimit={question.word_limit}
                      value={value}
                      readOnly={readOnly}
                      inputRef={(node) => {
                        if (node === null) {
                          inputs.current.delete(question.number);
                        } else {
                          inputs.current.set(question.number, node);
                        }
                      }}
                      onChange={(next) => {
                        onAnswer(question.id, next === "" ? null : next);
                      }}
                      onCommit={() => {
                        onCommit(question.id);
                      }}
                      onEnter={() => {
                        goNext(question.number);
                      }}
                    />
                  </div>
                ) : (
                  <div
                    className="room-question room-question--unsupported"
                    data-number={question.number}
                  >
                    <Notice kind="info">{t("unsupported", { number: question.number })}</Notice>
                  </div>
                )}
              </li>
            );
          })}
        </ol>
      </div>
    </section>
  );
}
