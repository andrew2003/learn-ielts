import type { Annotation } from "../../../api/practice";
import { uuidv7 } from "../../../api/uuid";

export type Item = Annotation;

export const MAX_ITEMS = 500;
export const MAX_NOTE = 2000;

/** Positions in a prompt are Unicode code points, the way the server counts them. */
export const toCodePoints = (text: string): string[] => Array.from(text);

export interface Span {
  start: number;
  end: number;
}

const BLANK = /_{3,}/;

/** The first blank of a prompt as code point offsets, or null when there is none. */
export function blankSpan(prompt: string): Span | null {
  const match = BLANK.exec(prompt);
  if (match === null) {
    return null;
  }
  const start = toCodePoints(prompt.slice(0, match.index)).length;
  return { start, end: start + match[0].length };
}

/** The parts of a prompt a learner can highlight: everything except the first blank. */
export function textSpans(prompt: string): Span[] {
  const length = toCodePoints(prompt).length;
  const blank = blankSpan(prompt);
  const spans =
    blank === null
      ? [{ start: 0, end: length }]
      : [
          { start: 0, end: blank.start },
          { start: blank.end, end: length },
        ];
  return spans.filter((span) => span.end > span.start);
}

export const highlightsOf = (items: readonly Item[], questionId: string): Span[] =>
  items
    .filter((item) => item.kind === "highlight" && item.question_id === questionId)
    .map((item) => ({ start: item.start ?? 0, end: item.end ?? 0 }))
    .sort((a, b) => a.start - b.start);

export const isMarked = (items: readonly Item[], questionId: string): boolean =>
  items.some((item) => item.kind === "mark" && item.question_id === questionId);

export const noteOf = (items: readonly Item[], questionId: string): string =>
  items.find((item) => item.kind === "note" && item.question_id === questionId)?.text ?? "";

export const markedIds = (items: readonly Item[]): Set<string> =>
  new Set(items.filter((item) => item.kind === "mark").map((item) => item.question_id));

/**
 * Adds a highlight; overlapping or touching highlights of the question become one item that keeps
 * the id of the first. Returns null when the list would pass the limit.
 */
export function addHighlight(
  items: readonly Item[],
  questionId: string,
  start: number,
  end: number,
): Item[] | null {
  if (end <= start) {
    return [...items];
  }
  const touching = (item: Item) =>
    item.kind === "highlight" &&
    item.question_id === questionId &&
    (item.start ?? 0) <= end &&
    start <= (item.end ?? 0);
  const merged = items.filter(touching);
  const first = merged[0];
  const from = Math.min(start, ...merged.map((item) => item.start ?? start));
  const to = Math.max(end, ...merged.map((item) => item.end ?? end));
  const next: Item = {
    id: first?.id ?? uuidv7(),
    kind: "highlight",
    question_id: questionId,
    start: from,
    end: to,
  };
  const out: Item[] = [];
  let placed = false;
  for (const item of items) {
    if (touching(item)) {
      if (!placed) {
        out.push(next);
        placed = true;
      }
    } else {
      out.push(item);
    }
  }
  if (!placed) {
    out.push(next);
  }
  return out.length > MAX_ITEMS ? null : out;
}

export const clearHighlights = (items: readonly Item[], questionId: string): Item[] =>
  items.filter((item) => !(item.kind === "highlight" && item.question_id === questionId));

/** Sets or removes the review flag of several questions. Returns null when it would pass the limit. */
export function setMarks(
  items: readonly Item[],
  ids: readonly string[],
  on: boolean,
): Item[] | null {
  const without = items.filter((item) => !(item.kind === "mark" && ids.includes(item.question_id)));
  if (!on) {
    return without;
  }
  const added: Item[] = ids.map((id) => ({ id: uuidv7(), kind: "mark", question_id: id }));
  const out = [...without, ...added];
  return out.length > MAX_ITEMS ? null : out;
}

/** One note a question; empty text removes it. Returns null when it would pass the limit. */
export function setNote(items: readonly Item[], questionId: string, text: string): Item[] | null {
  const old = items.find((item) => item.kind === "note" && item.question_id === questionId);
  const rest = items.filter((item) => item !== old);
  if (text === "") {
    return rest;
  }
  const next: Item = {
    id: old?.id ?? uuidv7(),
    kind: "note",
    question_id: questionId,
    text: text.slice(0, MAX_NOTE),
  };
  const out =
    old === undefined ? [...rest, next] : items.map((item) => (item === old ? next : item));
  return out.length > MAX_ITEMS ? null : out;
}

/** The highlights as pieces of one text, for rendering. */
export interface Piece {
  start: number;
  end: number;
  marked: boolean;
  /** An underscore run shown as an ellipsis; it counts as one unit of text. */
  atom: boolean;
}

const UNDERSCORES = /_{3,}/g;

/**
 * Splits the code points `from`..`to` of a prompt where a highlight starts or ends. With
 * `ellipsis`, a run of underscores becomes its own piece.
 */
export function piecesOf(
  prompt: string,
  from: number,
  to: number,
  highlights: readonly Span[],
  ellipsis: boolean,
): Piece[] {
  const points = toCodePoints(prompt);
  const end = Math.min(to, points.length);
  const cuts = new Set<number>([from, end]);
  for (const span of highlights) {
    for (const edge of [span.start, span.end]) {
      if (edge > from && edge < end) {
        cuts.add(edge);
      }
    }
  }
  const atoms: Span[] = [];
  if (ellipsis) {
    for (const match of points.slice(from, end).join("").matchAll(UNDERSCORES)) {
      const start =
        from + toCodePoints(points.slice(from, end).join("").slice(0, match.index)).length;
      const stop = start + match[0].length;
      atoms.push({ start, end: stop });
      cuts.add(start);
      cuts.add(stop);
    }
  }
  const sorted = [...cuts].sort((a, b) => a - b);
  const pieces: Piece[] = [];
  for (let i = 0; i + 1 < sorted.length; i += 1) {
    const start = sorted[i] ?? from;
    const stop = sorted[i + 1] ?? end;
    pieces.push({
      start,
      end: stop,
      marked: highlights.some((span) => span.start <= start && stop <= span.end),
      atom: atoms.some((atom) => atom.start === start && atom.end === stop),
    });
  }
  return pieces;
}

/**
 * The code point spans a selection covers inside one prompt element. Every rendered text node sits
 * in an element with `data-s` (its first code point); a node with `data-e` is an atom and counts
 * whole. Text that carries no `data-s` (a hidden label) and the blank are skipped, so a selection
 * across the blank gives one span on each side.
 */
export function rangeToOffsets(root: Element, range: Range): Span[] {
  const spans: Span[] = [];
  const walker = root.ownerDocument.createTreeWalker(root, 4);
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const text = node as Text;
    const holder = text.parentElement?.closest("[data-s]");
    if (holder === null || holder === undefined || !root.contains(holder)) {
      continue;
    }
    if (!range.intersectsNode(text)) {
      continue;
    }
    const from = text === range.startContainer ? range.startOffset : 0;
    const to = text === range.endContainer ? range.endOffset : text.data.length;
    if (to <= from) {
      continue;
    }
    const base = Number((holder as HTMLElement).dataset["s"]);
    if ((holder as HTMLElement).dataset["e"] !== undefined) {
      spans.push({ start: base, end: Number((holder as HTMLElement).dataset["e"]) });
      continue;
    }
    spans.push({
      start: base + toCodePoints(text.data.slice(0, from)).length,
      end: base + toCodePoints(text.data.slice(0, to)).length,
    });
  }
  return spans.filter((span) => span.end > span.start);
}
