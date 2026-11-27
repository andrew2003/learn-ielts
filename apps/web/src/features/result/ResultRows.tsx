import { Icon } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { AttemptResult } from "../../api/practice";

type Row = AttemptResult["questions"][number];

const REASONS = ["SPELLING", "WORD_LIMIT", "WRONG", "EMPTY"];

function clock(ms: number): string {
  const total = Math.floor(ms / 1000);
  return `${String(Math.floor(total / 60)).padStart(2, "0")}:${String(total % 60).padStart(2, "0")}`;
}

function givenText(given: Row["given"]): string {
  if (Array.isArray(given)) {
    return given.join(", ");
  }
  return given ?? "";
}

export interface ResultRowsProps {
  part: number;
  rows: readonly Row[];
}

/** The questions of one Part, each with the verdict as text and an icon. */
export function ResultRows({ part, rows }: ResultRowsProps) {
  const { t, i18n } = useTranslation("result");
  const list = new Intl.ListFormat(i18n.language, { style: "long", type: "conjunction" });
  return (
    <section className="result-part" aria-labelledby={`result-part-${String(part)}`}>
      <h2 id={`result-part-${String(part)}`}>{t("part", { part })}</h2>
      <ol className="result-rows">
        {rows.map((row) => {
          const given = givenText(row.given);
          const group = row.group;
          const firstOfGroup =
            group !== undefined &&
            group.order === "any" &&
            Math.min(...group.questions) === row.number;
          return (
            <li
              key={row.question_id}
              className="result-row"
              value={row.number}
              data-correct={row.correct ? "true" : "false"}
            >
              <span className="result-row__number" aria-hidden="true">
                {row.number}
              </span>
              <div className="result-row__body">
                {firstOfGroup ? (
                  <p className="result-row__group">
                    {t("group", { list: list.format(group.questions.map(String)) })}
                  </p>
                ) : null}
                <p>
                  <span className="result-row__label">
                    {t("row.number", { number: row.number })}
                  </span>{" "}
                  <span className="result-row__label">{t("row.yours")}</span>{" "}
                  <span className="result-row__given">{given === "" ? t("row.none") : given}</span>
                </p>
                <p className="result-row__verdict">
                  <Icon name={row.correct ? "success" : "error"} size={16} />{" "}
                  <strong>{row.correct ? t("row.correct") : t("row.incorrect")}</strong>
                  {row.reason === undefined ? null : (
                    <>
                      {" "}
                      <span>
                        {t(`reason.${REASONS.includes(row.reason) ? row.reason : "WRONG"}`)}
                      </span>
                    </>
                  )}
                </p>
                {row.correct ? null : (
                  <p>
                    <span className="result-row__label">{t("row.accepted")}</span>{" "}
                    {row.accepted.join(" / ")}
                  </p>
                )}
                {row.evidence === undefined ? null : (
                  <p className="result-row__evidence">
                    <span className="result-row__label">{t("row.evidence")}</span>{" "}
                    {row.evidence.text}
                    {row.evidence.start_ms !== undefined && row.evidence.end_ms !== undefined ? (
                      <>
                        {" "}
                        <span className="result-row__times">
                          {t("row.audio", {
                            from: clock(row.evidence.start_ms),
                            to: clock(row.evidence.end_ms),
                          })}
                        </span>
                      </>
                    ) : null}
                  </p>
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
