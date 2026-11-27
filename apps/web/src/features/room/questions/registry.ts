export const FILL_TYPES: ReadonlySet<string> = new Set([
  "form_completion",
  "note_completion",
  "sentence_completion",
  "table_completion",
  "short_answer",
]);

export const isFillType = (type: string): boolean => FILL_TYPES.has(type);

/** Instruction texts exist for these types; any other type uses the general line. */
export const INSTRUCTION_TYPES: ReadonlySet<string> = FILL_TYPES;

export type QuestionKind = "fill" | "choice" | "choice_many" | "select" | "other";

const SELECT_TYPES: ReadonlySet<string> = new Set([
  "matching",
  "map_labelling",
  "diagram_labelling",
]);

export function kindOf(type: string): QuestionKind {
  if (isFillType(type)) {
    return "fill";
  }
  if (type === "multiple_choice") {
    return "choice";
  }
  if (type === "multiple_choice_many") {
    return "choice_many";
  }
  return SELECT_TYPES.has(type) ? "select" : "other";
}

export const isPictureType = (type: string): boolean =>
  type === "map_labelling" || type === "diagram_labelling";
