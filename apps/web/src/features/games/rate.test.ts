import { describe, expect, test } from "vitest";

import { PATCH_SENTENCE, TYPE_BY_EAR, judgeTyped, typedRating } from "./rate";

describe("f07_r10_typed_answers_are_rated", () => {
  test.each([
    ["exact and fast", "curator", 5000, true, "exact", "easy"],
    ["exact in the middle", "curator", 9000, true, "exact", "good"],
    ["exact and slow", "curator", 15_001, true, "exact", "hard"],
    ["one change", "curater", 1000, true, "almost", "hard"],
    ["one letter added", "curatorr", 1000, true, "almost", "hard"],
    ["one letter dropped", "curatr", 1000, true, "almost", "hard"],
    ["two neighbours swapped", "curaotr", 1000, true, "almost", "hard"],
    ["two edits", "curatrs", 1000, true, "wrong", "again"],
    ["capitals and outer spaces", "  CuRator ", 1000, true, "exact", "easy"],
    ["timer off, fast", "curator", 100, false, "exact", "good"],
    ["timer off, slow", "curator", 60_000, false, "exact", "good"],
    ["timer off, almost", "curatr", 60_000, false, "almost", "hard"],
  ])("by ear: %s", (_name, value, elapsed, counting, verdict, rating) => {
    const judged = judgeTyped(value, "curator");
    expect(judged).toBe(verdict);
    expect(typedRating(judged, elapsed, counting ? TYPE_BY_EAR : null)).toBe(rating);
  });

  test("spaces collapse and a curly apostrophe is a plain one", () => {
    expect(judgeTyped("the  curator\u2019s  room", "the curator's room")).toBe("exact");
    expect(judgeTyped("don't", "don\u2019t")).toBe("exact");
  });

  test.each([
    [8000, "easy"],
    [8001, "good"],
    [20_000, "good"],
    [20_001, "hard"],
  ])("patch sentence after %i ms is %s", (elapsed, rating) => {
    expect(typedRating("exact", elapsed, PATCH_SENTENCE)).toBe(rating);
  });
});
