const escaped = (text: string): string => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** A sentence with the word, and its plain endings, in `mark`. */
export function MarkedSentence({ text, word }: { text: string; word: string }) {
  const pattern = new RegExp(
    `(?<![\\p{L}\\p{N}])(${escaped(word)}(?:s|es|d|ed|ing)?)(?![\\p{L}\\p{N}])`,
    "giu",
  );
  // The capture group puts every match at an odd position.
  return (
    <>
      {text
        .split(pattern)
        .map((piece, index) => (index % 2 === 1 ? <mark key={index}>{piece}</mark> : piece))}
    </>
  );
}
