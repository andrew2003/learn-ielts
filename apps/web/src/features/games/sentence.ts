export const GAP = "____";

const EDGE = "[\\p{Alphabetic}\\p{N}]";

/**
 * The sentence with the word blanked wherever it stands on its own, or null when it never does.
 * The same boundaries as the server, which only offers the game for such a sentence.
 */
export function blankWord(sentence: string, headword: string): string | null {
  const parts = headword
    .normalize("NFC")
    .split(/\s+/u)
    .filter((part) => part !== "")
    .map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  if (parts.length === 0) {
    return null;
  }
  const word = new RegExp(`(?<!${EDGE})${parts.join("\\s+")}(?!${EDGE})`, "giu");
  const text = sentence.normalize("NFC");
  const blanked = text.replace(word, GAP);
  return blanked === text ? null : blanked;
}
