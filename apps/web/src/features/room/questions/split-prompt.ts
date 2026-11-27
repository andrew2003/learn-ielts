export interface PromptParts {
  before: string;
  after: string;
  /** False when the prompt had no blank and the input simply follows the text. */
  hasBlank: boolean;
}

const BLANK = /_{3,}/;
const OTHER_BLANKS = /_{3,}/g;

/** The first run of three or more underscores is the blank; later runs become an ellipsis. */
export function splitPrompt(prompt: string): PromptParts {
  const match = BLANK.exec(prompt);
  if (match === null) {
    return { before: prompt, after: "", hasBlank: false };
  }
  return {
    before: prompt.slice(0, match.index),
    after: prompt.slice(match.index + match[0].length).replace(OTHER_BLANKS, "…"),
    hasBlank: true,
  };
}

export function countWords(text: string): number {
  return text.split(/\s+/).filter((word) => word !== "").length;
}
