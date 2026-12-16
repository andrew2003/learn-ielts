import type { ErrorStats } from "../../../api/learning";

const BOM = String.fromCharCode(0xfeff);
const HEADER = ["block", "key", "answered", "wrong", "rate_per_100"];
const FORMULA_START = /^[=+\-@]/;

export function cell(value: string | number | null | undefined): string {
  if (value === null || value === undefined) {
    return "";
  }
  let text = String(value);
  if (FORMULA_START.test(text)) {
    text = `'${text}`;
  }
  return /[",\r\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
}

type Line = (string | number | null)[];

/** The loaded numbers as CSV text with a byte order mark, so a spreadsheet reads UTF-8. */
export function toCsv(stats: ErrorStats): string {
  const rate = (value: number | null): number | null => (stats.enough_data ? value : null);
  const lines: Line[] = [
    HEADER,
    ["totals", "all", stats.totals.answered, stats.totals.wrong, rate(stats.totals.rate_per_100)],
  ];
  if (stats.previous !== null) {
    lines.push([
      "previous",
      "all",
      stats.previous.answered,
      stats.previous.wrong,
      rate(stats.previous.rate_per_100),
    ]);
  }
  for (const row of stats.by_skill) {
    lines.push(["skill", row.skill, row.answered, row.wrong, rate(row.rate_per_100)]);
  }
  for (const row of stats.by_cause) {
    lines.push(["cause", row.cause, null, row.count, null]);
  }
  lines.push(["cause", "OTHER_CAUSES", null, stats.other_count, null]);
  for (const row of stats.by_question_type) {
    lines.push([
      "question_type",
      row.question_type,
      row.answered,
      row.wrong,
      rate(row.rate_per_100),
    ]);
  }
  for (const row of stats.timeline) {
    lines.push(["day", row.date, row.answered, row.wrong, null]);
  }
  return `${BOM}${lines.map((line) => line.map(cell).join(",")).join("\r\n")}\r\n`;
}

export const csvFileName = (range: string, mode: string): string =>
  `error-stats-${range}-${mode}.csv`;

/** Gives the learner the file from the device; nothing is sent anywhere. */
export function downloadCsv(text: string, fileName: string): void {
  const url = URL.createObjectURL(new Blob([text], { type: "text/csv;charset=utf-8" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = fileName;
  document.body.append(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}
