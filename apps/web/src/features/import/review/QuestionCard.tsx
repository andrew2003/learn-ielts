import { Badge, Button, Notice } from "@learn-ielts/ui";
import type { KeyboardEvent, Ref } from "react";
import { useTranslation } from "react-i18next";

import type { PreviewQuestion } from "../../../api/content";
import { AnswerEditor } from "./AnswerEditor";
import { KNOWN_SOURCES, KNOWN_TYPES, isPoorMatch, known } from "./review-model";

export const KNOWN_FLAGS = [
  "NEEDS_CHECK_OCR",
  "NO_ANSWER",
  "VARIANTS_TO_APPROVE",
  "DUPLICATE_QUESTION",
  "QUESTION_OUT_OF_RANGE",
  "ANSWER_WITHOUT_QUESTION",
  "NEEDS_CHECK_EVIDENCE",
] as const;

export interface CardActions {
  editing: boolean;
  startEdit: () => void;
  stopEdit: () => void;
  saveAnswer: (values: string[]) => void;
  useAi: (values: string[]) => void;
  clearFlag: (flag: string) => void;
}

export interface QuestionCardProps {
  question: PreviewQuestion;
  selected: boolean;
  onSelect: () => void;
  /** Present on a narrow screen, where the page is on another tab. */
  onShowOnPage?: (() => void) | undefined;
  actions: CardActions;
  /** Code of the error the server gave for an edit of this question. */
  error?: string | undefined;
  errorText: (code: string) => string;
  bodyRef?: Ref<HTMLDivElement>;
}

export function QuestionCard({
  question,
  selected,
  onSelect,
  onShowOnPage,
  actions,
  error,
  errorText,
  bodyRef,
}: QuestionCardProps) {
  const { t } = useTranslation("import-review");
  const effective = question.answers.effective;
  const ai = question.answers.ai;
  const flags = question.flags ?? [];
  const select = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) {
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onSelect();
    }
  };
  const poor = isPoorMatch(question);
  const grouped = effective?.group != null;
  const aiDiffers =
    ai !== null && (effective === null || ai.accepted.join("\n") !== effective.accepted.join("\n"));
  return (
    <li
      className="review-card"
      data-selected={selected ? "true" : undefined}
      aria-current={selected ? "true" : undefined}
      data-question={question.number}
      onClick={onSelect}
    >
      <div
        ref={bodyRef}
        className="review-card__body"
        role="button"
        tabIndex={0}
        aria-pressed={selected}
        onKeyDown={select}
      >
        <span className="review-card__head">
          <span className="review-card__number">{t("card.number", { n: question.number })}</span>
          <span className="review-card__type">
            {t(`type.${known(KNOWN_TYPES, question.question_type)}`)}
          </span>
          {flags.length > 0 ? <Badge tone="warning">{t("card.needsCheck")}</Badge> : null}
          {poor ? <Badge tone="warning">{t("match.badge")}</Badge> : null}
        </span>
        <span className="review-card__prompt">{question.prompt}</span>
      </div>
      {effective === null ? (
        <p className="review-card__none">{t("card.noAnswer")}</p>
      ) : (
        <div className="review-card__answers">
          <ul className="review-chips" aria-label={t("card.answers", { n: question.number })}>
            {effective.accepted.map((value) => (
              <li key={value} className="review-chip">
                {value}
              </li>
            ))}
          </ul>
          <Badge tone={effective.source === "ai" ? "ai" : "neutral"}>
            {t(`source.${known(KNOWN_SOURCES, effective.source)}`)}
          </Badge>
        </div>
      )}
      {effective?.group == null ? null : (
        <p className="review-card__group">
          {t("card.group", { answers: effective.group.accepted_set.join(", ") })}
          {effective.group.order === "any" ? ` ${t("card.eitherOrder")}` : ""}
        </p>
      )}
      {grouped ? <p className="review-card__group">{t("card.groupedLocked")}</p> : null}
      {effective?.source === "ai" ? (
        <Notice kind="warning">
          <p>{t("card.aiWritten")}</p>
        </Notice>
      ) : null}
      {aiDiffers ? (
        <div className="review-card__ai">
          <p>{t("card.aiSuggests", { answers: ai.accepted.join(", ") })}</p>
          {grouped ? null : (
            <Button
              variant="secondary"
              onClick={() => {
                actions.useAi(ai.accepted);
              }}
            >
              {t("card.useAi")}
            </Button>
          )}
        </div>
      ) : null}
      {flags.length > 0 && (effective?.accepted.length ?? 0) > 1 ? (
        <p className="review-card__approve">{t("card.checkVariants")}</p>
      ) : null}
      {flags.map((flag) => (
        <div key={flag} className="review-card__flag">
          <span>{t(`flag.${known(KNOWN_FLAGS, flag)}`)}</span>
          <Button
            variant="secondary"
            onClick={() => {
              actions.clearFlag(flag);
            }}
          >
            {t("card.markChecked")}
          </Button>
        </div>
      ))}
      {question.evidence === undefined ? null : (
        <p className="review-card__evidence">{question.evidence.text}</p>
      )}
      {poor ? <p className="review-card__poor">{t("match.line")}</p> : null}
      {error === undefined ? null : (
        <p className="review-card__error" role="alert">
          {errorText(error)}
        </p>
      )}
      {actions.editing && !grouped ? (
        <AnswerEditor
          number={question.number}
          initial={effective?.accepted ?? []}
          onSave={actions.saveAnswer}
          onCancel={actions.stopEdit}
        />
      ) : (
        <div className="review-card__actions">
          {grouped ? null : (
            <Button
              variant="secondary"
              onClick={(event) => {
                event.stopPropagation();
                onSelect();
                actions.startEdit();
              }}
            >
              {t("card.edit")}
            </Button>
          )}
          {onShowOnPage === undefined ? null : (
            <Button
              variant="secondary"
              onClick={(event) => {
                event.stopPropagation();
                onShowOnPage();
              }}
            >
              {t("card.showOnPage")}
            </Button>
          )}
        </div>
      )}
    </li>
  );
}
