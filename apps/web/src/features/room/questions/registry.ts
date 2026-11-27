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
