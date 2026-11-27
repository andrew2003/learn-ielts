import type { PreviewQuestion, SectionPreview } from "../../../api/content";

export const KNOWN_TYPES = [
  "form_completion",
  "note_completion",
  "multiple_choice",
  "multiple_choice_many",
  "map_labelling",
  "short_answer",
  "matching",
  "sentence_completion",
  "table_completion",
  "diagram_labelling",
] as const;
export const KNOWN_SOURCES = ["user", "original", "ai"] as const;

/** Below this score the time of a sentence may not fit the audio (the server uses the same limit). */
export const LOW_MATCH = 0.6;
export const POOR_MATCH_FLAG = "NEEDS_CHECK_EVIDENCE";

export function isPoorMatch(question: PreviewQuestion): boolean {
  return (
    question.evidence !== undefined &&
    (question.evidence.align_score < LOW_MATCH || (question.flags ?? []).includes(POOR_MATCH_FLAG))
  );
}

export function known<T extends string>(list: readonly T[], value: string): T | "other" {
  return list.find((entry) => entry === value) ?? "other";
}

export type Entry =
  | { kind: "question"; number: number; question: PreviewQuestion }
  | { kind: "missing"; number: number };

export interface QuestionBlock {
  part: number;
  groups: {
    id: string;
    kind: string;
    instruction: string;
    first: number;
    last: number;
    entries: Entry[];
  }[];
  /** Entries of the part that no group claims. */
  loose: Entry[];
}

/**
 * The section laid out for the list: parts, their groups, their entries in number order.
 * A number the page has no question for (`missing`) sits at its place as a placeholder.
 */
export function blocksOf(
  section: SectionPreview,
  missing: readonly number[] = [],
): QuestionBlock[] {
  const entries: Entry[] = [
    ...section.questions.map((question) => ({
      kind: "question" as const,
      number: question.number,
      question,
    })),
    ...missing.map((number) => ({ kind: "missing" as const, number })),
  ].sort((a, b) => a.number - b.number);
  const partOfNumber = (number: number): number | undefined =>
    section.parts.find((part) =>
      part.groups.some((group) => number >= group.first_question && number <= group.last_question),
    )?.part;
  return [...section.parts]
    .sort((a, b) => a.part - b.part)
    .map((part) => {
      const mine = entries.filter((entry) =>
        entry.kind === "question"
          ? entry.question.part === part.part
          : partOfNumber(entry.number) === part.part,
      );
      const claimed = new Set<number>();
      const groups = part.groups.map((group) => {
        const inside = mine.filter(
          (entry) => entry.number >= group.first_question && entry.number <= group.last_question,
        );
        for (const entry of inside) {
          claimed.add(entry.number);
        }
        return {
          id: group.id,
          kind: group.kind,
          instruction: group.instruction,
          first: group.first_question,
          last: group.last_question,
          entries: inside,
        };
      });
      return { part: part.part, groups, loose: mine.filter((entry) => !claimed.has(entry.number)) };
    });
}

/** The page shown before anything is picked: that of the first question that has one. */
export function firstPageOf(questions: readonly PreviewQuestion[]): number {
  const withPage = questions
    .filter((question) => question.page_ref !== undefined)
    .sort((a, b) => a.number - b.number);
  return withPage[0]?.page_ref?.page ?? 1;
}
