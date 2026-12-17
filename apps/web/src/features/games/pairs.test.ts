import { describe, expect, test } from "vitest";

import { buildBoard, buildBoards } from "./pairs";
import type { PairCandidate } from "./pairs";

const card = (key: string, ...synonyms: string[]): PairCandidate<string> => ({
  key,
  headword: key,
  synonyms,
});
const numbered = (n: number) =>
  Array.from({ length: n }, (_, i) => card(`w${String(i)}`, `s${String(i)}`));
const first = () => 0;
const members = (cards: PairCandidate<string>[]) =>
  buildBoard(cards, first)?.pairs.map((pair) => pair.key);

describe("f07_r04_pairs_are_never_ambiguous", () => {
  test("a shared synonym is not used twice", () => {
    const cards = [card("big", "Large "), card("huge", "large"), ...numbered(3)];
    expect(members(cards)).toEqual(["big", "w0", "w1", "w2"]);
  });

  test("a synonym another member also has is left for another one", () => {
    const board = buildBoard(
      [card("big", "large"), card("huge", "large", "vast"), ...numbered(2)],
      first,
    );
    expect(board?.pairs.map((pair) => pair.synonym)).toEqual(["large", "s0", "s1"]);
  });

  test("a synonym that is a headword, or a headword that is a synonym, is left out", () => {
    expect(members([card("big", "huge"), card("huge", "vast"), ...numbered(3)])).toEqual([
      "big",
      "w0",
      "w1",
      "w2",
    ]);
    expect(members([card("huge", "vast"), card("big", "huge"), ...numbered(3)])).toEqual([
      "huge",
      "w0",
      "w1",
      "w2",
    ]);
  });

  test("a card without a free synonym is left out", () => {
    const cards = [card("none"), card("self", "Self"), ...numbered(3)];
    expect(members(cards)).toEqual(["w0", "w1", "w2"]);
  });

  test("the synonym column is in another order", () => {
    const board = buildBoard(numbered(4), () => 0.999);
    expect(board?.order).toHaveLength(4);
    expect(board?.order).not.toEqual(board?.pairs.map((pair) => pair.key));
    expect([...(board?.order ?? [])].sort()).toEqual(["w0", "w1", "w2", "w3"]);
  });

  test.each([
    [2, []],
    [3, [3]],
    [6, [6]],
    [7, [4, 3]],
    [8, [4, 4]],
    [12, [6, 6]],
  ])("%i usable cards make boards of %j", (n, sizes) => {
    expect(buildBoards(numbered(n), first).map((board) => board.pairs.length)).toEqual(sizes);
  });
});
