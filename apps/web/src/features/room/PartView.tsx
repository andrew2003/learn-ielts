import { Notice } from "@learn-ielts/ui";
import { useEffect, useMemo, useRef } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { AttemptContent, ResponseValue } from "../../api/practice";
import { NoteBox } from "./annotations/NoteBox";
import { highlightsOf, noteOf } from "./annotations/model";
import type { Item } from "./annotations/model";
import { PartTabs } from "./PartTabs";
import { ChoiceManyBlock } from "./questions/ChoiceManyBlock";
import { ChoiceQuestion } from "./questions/ChoiceQuestion";
import { assignPicks, blockOf, optionsOf, picksOf, sameValue } from "./questions/choice-model";
import type { QuestionGroup } from "./questions/choice-model";
import { FillQuestion } from "./questions/FillQuestion";
import { GroupHeader } from "./questions/GroupHeader";
import { INSTRUCTION_TYPES, isFillType, kindOf } from "./questions/registry";
import { SelectQuestion } from "./questions/SelectQuestion";
import { CheckButton, RevealMark } from "./practice/RevealMark";
import type { PracticeView } from "./practice/RevealMark";

type Question = AttemptContent["questions"][number];

export interface FocusRequest {
  number: number;
  nonce: number;
}

export interface PartViewProps {
  part: number;
  questions: Question[];
  groups: readonly QuestionGroup[] | undefined;
  values: Record<string, ResponseValue>;
  readOnly: boolean;
  annotations: readonly Item[];
  /** The number whose note box the learner just opened. */
  noteOpen: number | null;
  onNote: (questionId: string, text: string) => void;
  onCloseNote: () => void;
  focusRequest: FocusRequest | null;
  onAnswer: (questionId: string, value: ResponseValue) => void;
  onCommit: (questionId: string) => void;
  onFocusNumber: (number: number) => void;
  /** Enter on the last input of the Part. */
  onNextPart: () => void;
  /** Practice only: right and wrong marks, check buttons and the questions the server froze. */
  practice?: PracticeView | undefined;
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

function PracticeExtras({
  question,
  ordered,
  view,
}: {
  question: Question;
  ordered: Question[];
  view: PracticeView;
}) {
  const { t } = useTranslation("room");
  const members =
    kindOf(question.question_type) === "choice_many" ? blockOf(question, ordered) : [question];
  const marks = members.flatMap((member) => {
    const item = view.revealed[member.id];
    return item === undefined ? [] : [item];
  });
  const open = members.some((member) => !view.frozen.has(member.id));
  return (
    <>
      {marks.map((item) => (
        <RevealMark key={item.question_id} item={item} />
      ))}
      {view.policy === "after_question" && open ? (
        <CheckButton
          view={view}
          scope={{ type: "question", number: question.number }}
          label={t("practice.reveal.check")}
        />
      ) : null}
    </>
  );
}

export function PartView({
  part,
  questions,
  groups,
  values,
  readOnly: lockedAll,
  annotations,
  noteOpen,
  onNote,
  onCloseNote,
  focusRequest,
  onAnswer,
  onCommit,
  onFocusNumber,
  onNextPart,
  practice,
}: PartViewProps) {
  const { t } = useTranslation("room");
  const ordered = useMemo(
    () => questions.filter((q) => q.part === part).sort((a, b) => a.number - b.number),
    [questions, part],
  );
  const partGroups = useMemo(
    () => (groups ?? []).filter((g) => g.part === part).sort((a, b) => a.position - b.position),
    [groups, part],
  );
  const inputs = useRef(new Map<number, HTMLElement>());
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

  const register = (numbers: number[]) => (node: HTMLElement | null) => {
    for (const number of numbers) {
      if (node === null) {
        inputs.current.delete(number);
      } else {
        inputs.current.set(number, node);
      }
    }
  };

  const text = (value: ResponseValue | undefined): string | null =>
    typeof value === "string" && value !== "" ? value : null;

  const renderQuestion = (question: Question): ReactNode => {
    const kind = kindOf(question.question_type);
    const locked =
      practice !== undefined &&
      (kind === "choice_many" ? blockOf(question, ordered) : [question]).some((q) =>
        practice.frozen.has(q.id),
      );
    const readOnly = lockedAll || locked;
    const options = optionsOf(question, groups);
    const focus = () => {
      onFocusNumber(question.number);
    };
    const highlights = highlightsOf(annotations, question.id);
    if (kind === "fill") {
      const raw = values[question.id];
      return (
        <div onFocusCapture={focus}>
          <FillQuestion
            id={question.id}
            number={question.number}
            prompt={question.prompt}
            wordLimit={question.word_limit}
            value={typeof raw === "string" ? raw : ""}
            readOnly={readOnly}
            highlights={highlights}
            inputRef={register([question.number])}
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
      );
    }
    if (kind === "other" || options.length === 0) {
      return (
        <div className="room-question room-question--unsupported" data-number={question.number}>
          <Notice kind="info">
            {t(kind === "other" ? "unsupported" : "choice.missing", { number: question.number })}
          </Notice>
        </div>
      );
    }
    if (kind === "choice") {
      return (
        <div onFocusCapture={focus}>
          <ChoiceQuestion
            id={question.id}
            number={question.number}
            prompt={question.prompt}
            options={options}
            value={text(values[question.id])}
            readOnly={readOnly}
            highlights={highlights}
            firstRef={register([question.number])}
            onChange={(next) => {
              onAnswer(question.id, next);
            }}
            onCommit={() => {
              onCommit(question.id);
            }}
          />
        </div>
      );
    }
    if (kind === "choice_many") {
      const block = blockOf(question, ordered);
      const numbers = block.map((q) => q.number);
      return (
        <div onFocusCapture={focus}>
          <ChoiceManyBlock
            id={question.id}
            from={numbers[0] ?? question.number}
            to={numbers.at(-1) ?? question.number}
            prompt={question.prompt}
            options={options}
            picks={picksOf(values, block)}
            readOnly={readOnly}
            highlights={highlights}
            firstRef={register(numbers)}
            onChange={(letters) => {
              for (const [id, value] of Object.entries(assignPicks(block, letters))) {
                if (!sameValue(values[id], value)) {
                  onAnswer(id, value);
                }
              }
            }}
            onCommit={() => {
              for (const member of block) {
                onCommit(member.id);
              }
            }}
          />
        </div>
      );
    }
    return (
      <div onFocusCapture={focus}>
        <SelectQuestion
          id={question.id}
          number={question.number}
          prompt={question.prompt}
          options={options}
          value={text(values[question.id])}
          readOnly={readOnly}
          highlights={highlights}
          selectRef={register([question.number])}
          onChange={(next) => {
            onAnswer(question.id, next);
          }}
          onCommit={() => {
            onCommit(question.id);
          }}
        />
      </div>
    );
  };

  const shown = ordered.filter((question) => {
    if (kindOf(question.question_type) !== "choice_many") {
      return true;
    }
    return blockOf(question, ordered)[0]?.id === question.id;
  });

  const instructions =
    partGroups.length > 0 ? (
      partGroups.map((group) => (
        <div key={group.position}>
          <GroupHeader group={group} />
          {practice?.policy === "after_group" ? (
            <CheckButton
              view={practice}
              scope={{ type: "group", position: group.position }}
              label={t("practice.reveal.checkGroup")}
            />
          ) : null}
        </div>
      ))
    ) : (
      <ul className="room-part__instruction-lines">
        {runsOf(ordered).map((run) => (
          <li key={`${String(run.from)}-${run.type}`}>
            {t(
              INSTRUCTION_TYPES.has(run.type) ? `instructions.${run.type}` : "instructions.other",
              {
                from: run.from,
                to: run.to,
              },
            )}
          </li>
        ))}
      </ul>
    );

  const list = (
    <ol className="room-part__questions">
      {shown.map((question) => (
        <li key={question.id} className="room-part__item" value={question.number}>
          {renderQuestion(question)}
          {practice === undefined ? null : (
            <PracticeExtras question={question} ordered={ordered} view={practice} />
          )}
          {noteOpen === question.number || noteOf(annotations, question.id) !== "" ? (
            <NoteBox
              number={question.number}
              value={noteOf(annotations, question.id)}
              readOnly={lockedAll}
              autoFocus={noteOpen === question.number}
              onSave={(text) => {
                onNote(question.id, text);
              }}
              onEscape={onCloseNote}
            />
          ) : null}
        </li>
      ))}
    </ol>
  );

  return (
    <section className="room-part" aria-labelledby={`room-part-${String(part)}`}>
      <h2 id={`room-part-${String(part)}`} className="room-part__heading">
        {t("part.heading", { part })}
      </h2>
      {ordered.length === 0 ? <p>{t("part.none")}</p> : null}
      <PartTabs
        instructions={instructions}
        questions={list}
        focusNonce={focusRequest?.nonce ?? null}
      />
    </section>
  );
}
