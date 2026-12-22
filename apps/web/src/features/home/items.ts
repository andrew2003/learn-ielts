import type { TFunction } from "i18next";

import type { DailyItem, DailyItemKind } from "../../api/daily";
import { titleOf } from "../grammar/text";
import type { ExplainLanguage } from "../grammar/explain-lang";
import { sentenceToolPath } from "../listening/routes";

export const ITEM_KINDS: readonly DailyItemKind[] = [
  "vocab_review",
  "grammar_lesson",
  "grammar_review",
  "error_fix",
  "listening_guided",
  "listening_exercise",
];

export function itemPath(item: DailyItem): string {
  const { topic_code: topic, section_id: section, pattern_id: pattern } = item.target;
  switch (item.kind) {
    case "vocab_review":
      return "/vocabulary/review";
    case "grammar_lesson":
      return topic === null ? "/grammar" : `/grammar/lesson/${topic}`;
    case "grammar_review":
      return topic === null ? "/grammar" : `/grammar/review/${topic}`;
    case "error_fix":
      return pattern === null ? "/error-book" : `/error-book/patterns/${pattern}`;
    case "listening_guided":
      return "/listening/guided";
    case "listening_exercise":
      return section === null ? "/listening/practice" : sentenceToolPath(section);
  }
}

/** The item a run continues with: the one in progress, else a paused one, else the next new one. */
export function currentItem(items: readonly DailyItem[]): DailyItem | undefined {
  return (
    items.find((item) => item.state === "in_progress") ??
    items.find((item) => item.state === "paused") ??
    items.find((item) => item.state === "pending")
  );
}

export const kindKey = (kind: string): string =>
  (ITEM_KINDS as readonly string[]).includes(kind) ? `kind.${kind}` : "kind.other";

export function itemTitle(
  item: DailyItem,
  languages: readonly ExplainLanguage[],
  t: TFunction<"home">,
): string {
  const title = item.title === null ? "" : titleOf(item.title, languages);
  return title === "" ? t(kindKey(item.kind)) : title;
}
