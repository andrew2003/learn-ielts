import type { SectionPreview } from "../../../api/content";

export interface CheckItem {
  number: number;
  /** The question was not found on the page, so there is nothing to edit. */
  missing: boolean;
}

/**
 * The items to walk through: every question that a warning or a flag points at, in number order.
 * A hint that belongs to a part (no reading time) is not one of them.
 */
export function checkItemsOf(section: SectionPreview): CheckItem[] {
  const present = new Set(section.questions.map((question) => question.number));
  const numbers = new Set<number>();
  for (const warning of section.warnings) {
    if (warning.question !== undefined) {
      numbers.add(warning.question);
    }
  }
  for (const question of section.questions) {
    if ((question.flags ?? []).length > 0) {
      numbers.add(question.number);
    }
  }
  return [...numbers]
    .sort((a, b) => a - b)
    .map((number) => ({ number, missing: !present.has(number) }));
}

/** The item after (or before) a question number, wrapping around the ends. */
export function stepFrom(
  items: readonly CheckItem[],
  current: number | null,
  direction: 1 | -1,
): CheckItem | undefined {
  if (items.length === 0) {
    return undefined;
  }
  if (direction === 1) {
    return items.find((item) => current === null || item.number > current) ?? items[0];
  }
  const before = items.filter((item) => current === null || item.number < current);
  return before[before.length - 1] ?? items[items.length - 1];
}
