import { describe, expect, test } from "vitest";

import {
  MAX_ITEMS,
  addHighlight,
  blankSpan,
  clearHighlights,
  piecesOf,
  setMarks,
  setNote,
  textSpans,
} from "./model";
import type { Item } from "./model";

const Q = "0192f9a0-7c3e-7b52-9a10-3d5e8f2b0001";
const full = (): Item[] =>
  Array.from({ length: MAX_ITEMS }, (_, i) => ({
    id: `0192f9a0-7c3e-7b52-9a10-3d5e8f4b${String(i).padStart(4, "0")}`,
    kind: "highlight" as const,
    question_id: Q,
    start: i * 10,
    end: i * 10 + 1,
  }));

describe("annotation model", () => {
  test("f02_r05_the_501st_item_is_refused", () => {
    expect(addHighlight(full(), Q, 9000, 9001)).toBeNull();
    expect(setMarks(full(), [Q], true)).toBeNull();
    expect(setNote(full(), Q, "x")).toBeNull();
    expect(addHighlight(full(), Q, 1, 5)).toHaveLength(MAX_ITEMS);
  });

  test("f02_r05_blank_and_text_spans_count_code_points", () => {
    const prompt = "\u{1F600} a ______ b";
    expect(blankSpan(prompt)).toEqual({ start: 4, end: 10 });
    expect(textSpans(prompt)).toEqual([
      { start: 0, end: 4 },
      { start: 10, end: 12 },
    ]);
    expect(blankSpan("no blank")).toBeNull();
  });

  test("f02_r05_a_later_blank_becomes_one_ellipsis_piece_with_raw_offsets", () => {
    const pieces = piecesOf("x ___ y ____ z", 5, 14, [], true);
    expect(pieces.map((p) => [p.start, p.end, p.atom])).toEqual([
      [5, 8, false],
      [8, 12, true],
      [12, 14, false],
    ]);
  });

  test("f02_r05_clear_removes_only_highlights_of_the_question", () => {
    const items: Item[] = [
      { id: "a", kind: "highlight", question_id: Q, start: 0, end: 2 },
      { id: "b", kind: "mark", question_id: Q },
    ];
    expect(clearHighlights(items, Q)).toEqual([items[1]]);
  });

  test("f02_r05_an_empty_note_deletes_the_note", () => {
    const withNote = setNote([], Q, "hello") ?? [];
    expect(withNote).toHaveLength(1);
    expect(setNote(withNote, Q, "")).toEqual([]);
  });
});
