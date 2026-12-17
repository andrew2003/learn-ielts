import type { CardContextInput } from "../../../api/vocabulary";
import type { LookupRequest } from "../../vocab/LookupDialog";
import { blankSpan, rangeToOffsets, toCodePoints } from "../annotations/model";

export interface Caret {
  node: Node;
  offset: number;
}

// The two ways browsers offer; which one exists differs, so neither is taken for granted.
interface CaretSources {
  caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
  caretRangeFromPoint?: (x: number, y: number) => Range | null;
}

/** The caret nearest to a point is also reported for blank space, so the glyphs must hold it. */
function onText({ node, offset }: Caret, x: number, y: number): boolean {
  if (!(node instanceof Text)) {
    return false;
  }
  const range = document.createRange();
  range.setStart(node, Math.max(offset - 1, 0));
  range.setEnd(node, Math.min(offset + 1, node.length));
  return [...range.getClientRects()].some(
    (rect) => x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom,
  );
}

export const lookupEnv = {
  caretAt: (x: number, y: number): Caret | null => {
    const doc = document as unknown as CaretSources;
    const position = doc.caretPositionFromPoint?.(x, y);
    let caret: Caret | null =
      position === null || position === undefined
        ? null
        : { node: position.offsetNode, offset: position.offset };
    if (caret === null) {
      const range = doc.caretRangeFromPoint?.(x, y);
      caret =
        range === null || range === undefined
          ? null
          : { node: range.startContainer, offset: range.startOffset };
    }
    return caret !== null && onText(caret, x, y) ? caret : null;
  },
};

const MAX_WORDS = 6;
const MAX_CHARS = 100;
const MAX_SENTENCE = 500;
const WORD_CHAR = /[\p{L}'’-]/u;

/** The word of `text` that holds or ends at the code point `at`. */
export function wordAround(text: string, at: number): string {
  const points = toCodePoints(text);
  const isWord = (index: number) => WORD_CHAR.test(points[index] ?? "");
  let from = isWord(at) ? at : at - 1;
  if (!isWord(from)) {
    return "";
  }
  let to = from + 1;
  while (isWord(from - 1)) {
    from -= 1;
  }
  while (isWord(to)) {
    to += 1;
  }
  return points
    .slice(from, to)
    .join("")
    .replace(/^['’-]+|['’-]+$/g, "");
}

/** The sentence of `text` around the code point `at`, with the blank kept as `____`. */
export function sentenceAround(text: string, at: number): string | null {
  const points = toCodePoints(text);
  let start = 0;
  let found = "";
  for (let i = 0; i < points.length; i += 1) {
    const ends = /[.!?]/.test(points[i] ?? "") && /\s|^$/.test(points[i + 1] ?? "");
    if (ends || i === points.length - 1) {
      found = points.slice(start, i + 1).join("");
      if (at <= i) {
        break;
      }
      start = i + 1;
    }
  }
  const sentence = found.replace(/_{3,}/g, "____").trim();
  return sentence === "" || toCodePoints(sentence).length > MAX_SENTENCE ? null : sentence;
}

export interface LookupSource {
  promptOf: (questionId: string) => string | undefined;
  sectionId: string | undefined;
}

function promptRoot(node: Node): { root: Element; id: string } | null {
  const element = node instanceof Element ? node : node.parentElement;
  const root = element?.closest("[data-prompt]") ?? null;
  const id = root?.getAttribute("data-question") ?? null;
  return root === null || id === null ? null : { root, id };
}

function contextOf(
  prompt: string,
  at: number,
  sectionId: string | undefined,
): CardContextInput | undefined {
  const sentence = sentenceAround(prompt, at);
  if (sentence === null) {
    return undefined;
  }
  return {
    sentence,
    source_kind: "listening",
    ...(sectionId === undefined ? {} : { section_id: sectionId }),
  };
}

/** A click on a word of a question's text; null for anything else. */
export function lookupAtPoint(
  target: Element,
  x: number,
  y: number,
  source: LookupSource,
): LookupRequest | null {
  if (
    target.closest("input, select, textarea, button, label, a") !== null ||
    window.getSelection()?.isCollapsed === false
  ) {
    return null;
  }
  const clicked = promptRoot(target);
  const caret = lookupEnv.caretAt(x, y);
  if (clicked === null || caret === null || !clicked.root.contains(caret.node)) {
    return null;
  }
  const holder = caret.node.parentElement?.closest<HTMLElement>("[data-s]") ?? null;
  const prompt = source.promptOf(clicked.id);
  if (holder === null || holder.dataset["e"] !== undefined || prompt === undefined) {
    return null;
  }
  const before = (caret.node.textContent ?? "").slice(0, caret.offset);
  const at = Number(holder.dataset["s"]) + toCodePoints(before).length;
  const word = wordAround(prompt, at);
  // The blank of a fill question is not a word.
  const blank = blankSpan(prompt);
  if (word === "" || (blank !== null && at > blank.start && at < blank.end)) {
    return null;
  }
  return { word, context: contextOf(prompt, at, source.sectionId) };
}

/** What the "Look up" button opens: the selected words, or an empty field. */
export function lookupFromSelection(source: LookupSource): LookupRequest {
  const selection = window.getSelection();
  if (selection === null || selection.rangeCount === 0 || selection.isCollapsed) {
    return { word: "" };
  }
  const range = selection.getRangeAt(0);
  const found = promptRoot(range.commonAncestorContainer);
  const prompt = found === null ? undefined : source.promptOf(found.id);
  const spans = found === null ? [] : rangeToOffsets(found.root, range);
  const first = spans[0];
  const last = spans.at(-1);
  const raw =
    prompt === undefined || first === undefined || last === undefined
      ? selection.toString()
      : toCodePoints(prompt).slice(first.start, last.end).join("");
  const word = raw
    .replace(/_{3,}/g, " ")
    .replace(/\s+/g, " ")
    .replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
  if (word === "" || word.length > MAX_CHARS || word.split(" ").length > MAX_WORDS) {
    return { word: "" };
  }
  return {
    word,
    context:
      prompt === undefined || first === undefined
        ? undefined
        : contextOf(prompt, first.start, source.sectionId),
  };
}
