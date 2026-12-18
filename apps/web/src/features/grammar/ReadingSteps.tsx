import { useTranslation } from "react-i18next";

import type { GrammarLesson } from "../../api/grammar";
import { useExplainLanguages } from "./explain-lang";
import { OriginLabel } from "./labels";
import { localized } from "./text";

/** Examples from the learner's own work come first; the rest keep the server's order. */
export function orderExamples(examples: GrammarLesson["examples"]): GrammarLesson["examples"] {
  return [
    ...examples.filter((e) => e.from_your_work),
    ...examples.filter((e) => !e.from_your_work),
  ];
}

export function ExamplesStep({ lesson }: { lesson: GrammarLesson }) {
  const { t } = useTranslation("grammar");
  const languages = useExplainLanguages();
  return (
    <ul className="grammar-list">
      {orderExamples(lesson.examples).map((example) => (
        <li key={example.sentence} className="grammar-card">
          {example.from_your_work ? (
            <p className="grammar-own">{t("examples.fromYourWork")}</p>
          ) : null}
          <p className="grammar-sentence">{example.sentence}</p>
          {languages.includes("vi") && example.translation_vi !== null ? (
            <p className="grammar-muted">{example.translation_vi}</p>
          ) : null}
        </li>
      ))}
    </ul>
  );
}

export function RuleStep({ lesson }: { lesson: GrammarLesson }) {
  const { t } = useTranslation("grammar");
  const languages = useExplainLanguages();
  return (
    <div className="grammar-stack">
      <OriginLabel origin={lesson.origin} />
      {localized(lesson.rule, languages).map((line) => (
        <p key={line} className="grammar-rule">
          {line}
        </p>
      ))}
      {lesson.common_mistakes.length === 0 ? null : (
        <>
          <h3>{t("rule.mistakes")}</h3>
          <ul className="grammar-list">
            {lesson.common_mistakes.map((mistake) => (
              <li key={mistake.wrong} className="grammar-card">
                <p>
                  <span className="grammar-wrong">
                    {t("rule.wrong")} <span aria-hidden="true">✗</span>
                  </span>{" "}
                  {mistake.wrong}
                </p>
                <p>
                  <span className="grammar-right">
                    {t("rule.right")} <span aria-hidden="true">✓</span>
                  </span>{" "}
                  {mistake.right}
                </p>
                {localized(mistake.note, languages).map((line) => (
                  <p key={line} className="grammar-muted">
                    {line}
                  </p>
                ))}
              </li>
            ))}
          </ul>
        </>
      )}
      {lesson.sources.length === 0 ? null : (
        <>
          <h3>{t("rule.sources")}</h3>
          <ul className="grammar-list">
            {lesson.sources.map((source) => (
              <li key={source.url}>
                <a href={source.url} target="_blank" rel="noopener noreferrer">
                  {source.title}
                </a>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
