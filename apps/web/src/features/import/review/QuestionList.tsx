import { Notice } from "@learn-ielts/ui";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { PreviewQuestion } from "../../../api/content";
import { QuestionCard } from "./QuestionCard";
import type { CardActions } from "./QuestionCard";
import { KNOWN_TYPES, known } from "./review-model";
import type { Entry, QuestionBlock } from "./review-model";

export interface QuestionListProps {
  blocks: QuestionBlock[];
  selected: number | null;
  onSelect: (number: number) => void;
  onShowOnPage?: ((number: number) => void) | undefined;
  actionsOf: (question: PreviewQuestion) => CardActions;
  errorOf: (number: number) => string | undefined;
  errorText: (code: string) => string;
  registerBody: (number: number, element: HTMLElement | null) => void;
  /** What sits above the cards: the bar with the save state and the items to check. */
  header: ReactNode;
}

export function QuestionList({
  blocks,
  selected,
  onSelect,
  onShowOnPage,
  actionsOf,
  errorOf,
  errorText,
  registerBody,
  header,
}: QuestionListProps) {
  const { t } = useTranslation("import-review");
  const card = (entry: Entry) => {
    if (entry.kind === "missing") {
      return (
        <li
          key={`missing-${String(entry.number)}`}
          className="review-card review-card--missing"
          data-selected={selected === entry.number ? "true" : undefined}
          aria-current={selected === entry.number ? "true" : undefined}
          data-question={entry.number}
          onClick={() => {
            onSelect(entry.number);
          }}
        >
          <div
            ref={(element) => {
              registerBody(entry.number, element);
            }}
            className="review-card__body"
            role="button"
            tabIndex={0}
            aria-pressed={selected === entry.number}
            onKeyDown={(event) => {
              if (event.key === "Enter" || event.key === " ") {
                event.preventDefault();
                onSelect(entry.number);
              }
            }}
          >
            <Notice kind="warning">
              <p>{t("card.missing", { n: entry.number })}</p>
            </Notice>
          </div>
        </li>
      );
    }
    const question = entry.question;
    return (
      <QuestionCard
        key={question.number}
        question={question}
        selected={selected === question.number}
        onSelect={() => {
          onSelect(question.number);
        }}
        onShowOnPage={
          onShowOnPage === undefined
            ? undefined
            : () => {
                onShowOnPage(question.number);
              }
        }
        actions={actionsOf(question)}
        error={errorOf(question.number)}
        errorText={errorText}
        bodyRef={(element) => {
          registerBody(question.number, element);
        }}
      />
    );
  };
  return (
    <div className="review-list">
      {header}
      {blocks.map((block) => (
        <section
          key={block.part}
          className="review-part"
          aria-label={t("list.part", { part: block.part })}
        >
          <h2 className="review-part__title">{t("list.part", { part: block.part })}</h2>
          {block.groups.map((group) =>
            group.entries.length === 0 ? null : (
              <div key={group.id} className="review-group">
                <h3 className="review-group__title">
                  {t(`type.${known(KNOWN_TYPES, group.kind)}`)}
                  {" · "}
                  {t("list.range", { first: group.first, last: group.last })}
                </h3>
                <p className="review-group__instruction">{group.instruction}</p>
                <ul className="review-cards">{group.entries.map(card)}</ul>
              </div>
            ),
          )}
          {block.loose.length === 0 ? null : (
            <ul className="review-cards">{block.loose.map(card)}</ul>
          )}
        </section>
      ))}
    </div>
  );
}
