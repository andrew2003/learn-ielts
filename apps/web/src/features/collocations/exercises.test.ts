import { describe, expect, test } from "vitest";

import { huntRight, sentenceWords } from "./exercises";
import type { Exercise } from "./exercises";

const buttons = (sentence: string) => sentenceWords(sentence).words.map((word) => word.text);

const hunt = (phrase: string, sentence: string): Exercise => ({
  id: "1",
  phrase,
  accepted: [phrase],
  meaning: { vi: null, en: null },
  sentence,
  wrong: null,
});

/** The places of the named words among the buttons. */
const chosen = (sentence: string, names: string[]) =>
  new Set(names.map((name) => buttons(sentence).indexOf(name)));

describe("f07_r24_a_button_is_a_whole_word", () => {
  test.each([
    ["We visit a café today.", ["We", "visit", "a", "café", "today"]],
    ["A naïve answer.", ["A", "naïve", "answer"]],
    ["The café\u2019s menu, rock'n'roll!", ["The", "café\u2019s", "menu", "rock'n'roll"]],
    ["'Quoted' words", ["Quoted", "words"]],
  ])("%s", (sentence, expected) => {
    expect(buttons(sentence)).toEqual(expected);
  });

  test("nothing of the sentence is lost between the buttons", () => {
    const sentence = "A naïve visit \u2014 to the café.";
    const { words, rest } = sentenceWords(sentence);
    expect(words.map((word) => word.before + word.text).join("") + rest).toBe(sentence);
  });

  test("a phrase with such a word is found by choosing its words", () => {
    const sentence = "We visit a café today.";
    const exercise = hunt("visit a café", sentence);
    expect(huntRight(exercise, chosen(sentence, ["visit", "café"]))).toBe(true);
    expect(huntRight(exercise, chosen(sentence, ["visit", "a", "café"]))).toBe(true);
    expect(huntRight(exercise, chosen(sentence, ["visit"]))).toBe(false);
    expect(huntRight(exercise, chosen(sentence, ["visit", "café", "today"]))).toBe(false);
  });
});
