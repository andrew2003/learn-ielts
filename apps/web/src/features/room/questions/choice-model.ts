import type { AttemptContent, ResponseValue } from "../../../api/practice";

export type Question = AttemptContent["questions"][number];
export type QuestionGroup = NonNullable<AttemptContent["question_groups"]>[number];
export interface ChoiceOption {
  letter: string;
  text: string;
}

/** The question's own choices, else the choices of its group. */
export function optionsOf(
  question: Question,
  groups: readonly QuestionGroup[] | undefined,
): ChoiceOption[] {
  if (question.options !== undefined && question.options.length > 0) {
    return question.options;
  }
  const group = groups?.find(
    (candidate) =>
      candidate.position === question.question_group && candidate.part === question.part,
  );
  return group?.options ?? [];
}

/** The questions of a "choose several" block, in number order. A question of no group is a block of one. */
export function blockOf(question: Question, questions: readonly Question[]): Question[] {
  if (question.question_group === undefined) {
    return [question];
  }
  return questions
    .filter(
      (candidate) =>
        candidate.question_group === question.question_group &&
        candidate.part === question.part &&
        candidate.question_type === question.question_type,
    )
    .sort((a, b) => a.number - b.number);
}

const compare = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/** The letters picked in a block: flat, no repeats, sorted. */
export function picksOf(
  values: Readonly<Record<string, ResponseValue | undefined>>,
  block: readonly Question[],
): string[] {
  const letters = new Set<string>();
  for (const question of block) {
    const value = values[question.id];
    const list = Array.isArray(value) ? value : typeof value === "string" ? [value] : [];
    for (const letter of list) {
      if (letter !== "") {
        letters.add(letter);
      }
    }
  }
  return [...letters].sort(compare);
}

/** One letter for each question of the block in alphabetical order; an unused question gets `null`. */
export function assignPicks(
  block: readonly Question[],
  letters: readonly string[],
): Record<string, ResponseValue> {
  const sorted = [...letters].sort(compare);
  const out: Record<string, ResponseValue> = {};
  block.forEach((question, index) => {
    const letter = sorted[index];
    out[question.id] = letter === undefined ? null : [letter];
  });
  return out;
}

export const sameValue = (a: ResponseValue | undefined, b: ResponseValue): boolean =>
  JSON.stringify(a ?? null) === JSON.stringify(b);
