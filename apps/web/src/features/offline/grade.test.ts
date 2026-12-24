import { describe, expect, test } from "vitest";

import { isCorrect, matches } from "./grade";

const same = (a: string, b: string) => matches(a, [b]);

/** The vectors of `services/learning/src/grammar/grade.rs`. */
describe("f08_r08_offline_grading_matches_the_server", () => {
  test("contractions equal their long forms", () => {
    for (const [a, b] of [
      ["I'm", "I am"],
      ["I\u2019m", "I am"],
      ["isn't", "is not"],
      ["don't", "do not"],
      ["can't", "cannot"],
      ["can't", "can not"],
      ["it's", "it is"],
      ["They're", "they are"],
      ["we've", "we have"],
      ["she'll", "she will"],
      ["Won't", "will not"],
    ] as const) {
      expect(same(a, b), `${a} / ${b}`).toBe(true);
      expect(same(b, a), `${b} / ${a}`).toBe(true);
    }
  });

  test("dotted abbreviations equal the plain ones", () => {
    expect(same("8 am", "8 a.m.")).toBe(true);
    expect(same("8 a.m.", "8 am")).toBe(true);
    expect(same("8 a.m", "8 a.m.")).toBe(true);
    expect(same("eg", "e.g.")).toBe(true);
    expect(same("He left at 5 p.m. today.", "he left at 5 pm today")).toBe(true);
  });

  test("other answers and ambiguous forms stay different", () => {
    expect(same("He is", "He was")).toBe(false);
    expect(same("I'd go", "I would go")).toBe(false);
    expect(same("John's book", "John is book")).toBe(false);
    expect(same("", "")).toBe(false);
  });

  test("a final mark is ignored but commas count", () => {
    expect(same("Yes, I am.", "yes, i am")).toBe(true);
    expect(same("Yes I am.", "Yes, I am.")).toBe(false);
    expect(same("However I left", "However, I left")).toBe(false);
    expect(same("I left; he stayed", "I left he stayed")).toBe(false);
    expect(same("I went home then I slept", "I went home. Then I slept")).toBe(false);
    expect(same("However , I left", "However, I left")).toBe(true);
  });

  test("contractions and abbreviations fold next to punctuation", () => {
    expect(same("Yes, I'm, sure", "Yes, I am, sure")).toBe(true);
    expect(same("I can't, sorry", "I can not, sorry")).toBe(true);
    expect(same("I can't. Sorry", "I cannot. Sorry")).toBe(true);
    expect(same("At 8 a.m., we met", "At 8 am, we met")).toBe(true);
    expect(same("At 8 a.m. we met", "At 8 am, we met")).toBe(false);
  });

  test("reorder needs exactly the pieces", () => {
    const pieces = ["is", "in this river", "the water", "cold"];
    const accepted = ["The water in this river is cold."];
    const grade = (value: string | string[]) => isCorrect(value, pieces, accepted);
    expect(grade(["the water", "in this river", "is", "cold"])).toBe(true);
    expect(grade(["the water", "in this river", "is"])).toBe(false);
    expect(grade(["the water", "the water", "is", "cold"])).toBe(false);
    expect(grade(["the water", "in this river", "is", "hot"])).toBe(false);
    expect(grade("The water in this river is cold")).toBe(true);
    expect(grade(["is", "the water", "in this river", "cold"])).toBe(false);
  });
});
