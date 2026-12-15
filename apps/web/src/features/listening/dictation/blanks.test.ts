import { expect, test } from "vitest";

import { hiddenIndexes, splitWords } from "./blanks";

const words = (text: string) => splitWords(text);

test("f03_r13_levels_hide_the_right_words_words_level_hides_the_two_longest", () => {
  expect(hiddenIndexes(words("The library opens at nine on weekdays."), "words")).toEqual([1, 6]);
});

test("f03_r13_levels_hide_the_right_words_ties_go_to_the_earliest", () => {
  expect(hiddenIndexes(words("one two six ten four"), "words")).toEqual([0, 4]);
  expect(hiddenIndexes(words("aaa bbb ccc dddd"), "words")).toEqual([0, 3]);
});

test("f03_r13_levels_hide_the_right_words_short_words_only_hide_the_longest", () => {
  expect(hiddenIndexes(words("to be or it"), "words")).toEqual([0]);
  expect(hiddenIndexes(words("go on"), "words")).toEqual([0]);
  expect(hiddenIndexes(words("is a mouse"), "words")).toEqual([2]);
});

test("f03_r13_levels_hide_the_right_words_half_hides_the_second_half_rounded_up", () => {
  expect(hiddenIndexes(words("one two three four"), "half")).toEqual([2, 3]);
  expect(hiddenIndexes(words("one two three four five"), "half")).toEqual([2, 3, 4]);
});

test("f03_r13_levels_hide_the_right_words_full_hides_everything_and_one_word_sentences_work", () => {
  expect(hiddenIndexes(words("one two three"), "full")).toEqual([0, 1, 2]);
  expect(hiddenIndexes(words("Yes."), "words")).toEqual([0]);
  expect(hiddenIndexes(words("Yes."), "half")).toEqual([0]);
  expect(hiddenIndexes(words("Yes."), "full")).toEqual([0]);
  expect(hiddenIndexes([], "full")).toEqual([]);
});
