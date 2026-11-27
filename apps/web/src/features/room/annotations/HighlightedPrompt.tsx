import { piecesOf, toCodePoints } from "./model";
import type { Span } from "./model";

export interface HighlightedPromptProps {
  prompt: string;
  /** First and last code point of the prompt to show; the whole prompt by default. */
  from?: number;
  to?: number;
  highlights: readonly Span[];
  /** Later blanks show as an ellipsis; offsets stay those of the raw prompt. */
  ellipsis?: boolean;
}

/** Prompt text with highlighted runs in `mark`. Text is always a text node, never HTML. */
export function HighlightedPrompt({
  prompt,
  from = 0,
  to = toCodePoints(prompt).length,
  highlights,
  ellipsis = false,
}: HighlightedPromptProps) {
  const points = toCodePoints(prompt);
  return (
    <>
      {piecesOf(prompt, from, to, highlights, ellipsis).map((piece) => {
        const text = piece.atom ? "…" : points.slice(piece.start, piece.end).join("");
        const extra = piece.atom ? { "data-e": piece.end } : {};
        return piece.marked ? (
          <mark key={piece.start} className="room-mark" data-s={piece.start} {...extra}>
            {text}
          </mark>
        ) : (
          <span key={piece.start} data-s={piece.start} {...extra}>
            {text}
          </span>
        );
      })}
    </>
  );
}
