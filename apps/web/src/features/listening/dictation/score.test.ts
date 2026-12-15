import { expect, test } from "vitest";

import { scoreDictation } from "./score";
import type { DictationLevel } from "../../../api/learning";

type Row = [
  string,
  string,
  string,
  DictationLevel,
  {
    total: number;
    correct: number;
    missing: number;
    extra: number;
    misspelled: number;
    wrong_form: number;
  },
];

const ROWS: Row[] = [
  [
    "exact",
    "The library opens at nine",
    "the library opens at nine",
    "full",
    { total: 5, correct: 5, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "case ignored",
    "Hello World",
    "HELLO world",
    "full",
    { total: 2, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "edge punctuation ignored",
    "Hello, world.",
    "hello world",
    "full",
    { total: 2, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "typed punctuation ignored",
    "hello world",
    '"hello," world!',
    "full",
    { total: 2, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "curly apostrophe",
    "It’s open",
    "it's open",
    "full",
    { total: 3, correct: 3, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "contraction expanded in the typed text",
    "I don't know",
    "I do not know",
    "full",
    { total: 4, correct: 4, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "contraction typed, expanded expected",
    "I do not know",
    "I don't know",
    "full",
    { total: 4, correct: 4, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "cannot equals can not",
    "I cannot go",
    "I can't go",
    "full",
    { total: 4, correct: 4, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "we are",
    "we're here",
    "we are here",
    "full",
    { total: 3, correct: 3, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "will",
    "they'll come",
    "they will come",
    "full",
    { total: 3, correct: 3, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "gonna is not special",
    "going to leave",
    "gonna leave",
    "full",
    { total: 3, correct: 1, missing: 2, extra: 1, misspelled: 0, wrong_form: 0 },
  ],
  [
    "one missing word",
    "the library opens at nine",
    "the library opens nine",
    "full",
    { total: 5, correct: 4, missing: 1, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "one extra word",
    "the library opens",
    "the big library opens",
    "full",
    { total: 3, correct: 3, missing: 0, extra: 1, misspelled: 0, wrong_form: 0 },
  ],
  [
    "empty input",
    "the library opens",
    "",
    "full",
    { total: 3, correct: 0, missing: 3, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "blank spaces only",
    "the library",
    "   ",
    "full",
    { total: 2, correct: 0, missing: 2, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "typed text longer than expected",
    "go home",
    "go home now please today",
    "full",
    { total: 2, correct: 2, missing: 0, extra: 3, misspelled: 0, wrong_form: 0 },
  ],
  [
    "short word, one letter off",
    "the green door",
    "the grean door",
    "full",
    { total: 3, correct: 2, missing: 0, extra: 0, misspelled: 1, wrong_form: 0 },
  ],
  [
    "short word, two letters off is wrong",
    "green",
    "grxxn",
    "full",
    { total: 1, correct: 0, missing: 1, extra: 1, misspelled: 0, wrong_form: 0 },
  ],
  [
    "long word, two letters off is misspelled",
    "library",
    "libary x",
    "full",
    { total: 1, correct: 0, missing: 0, extra: 1, misspelled: 1, wrong_form: 0 },
  ],
  [
    "long word, three letters off is wrong",
    "library",
    "lbry",
    "full",
    { total: 1, correct: 0, missing: 1, extra: 1, misspelled: 0, wrong_form: 0 },
  ],
  [
    "numbers never misspelled",
    "room 1950",
    "room 1951",
    "full",
    { total: 2, correct: 1, missing: 1, extra: 1, misspelled: 0, wrong_form: 0 },
  ],
  [
    "wrong form plural",
    "two cat sit",
    "two cats sit",
    "full",
    { total: 3, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 1 },
  ],
  [
    "wrong form past",
    "they walk fast",
    "they walked fast",
    "full",
    { total: 3, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 1 },
  ],
  [
    "wrong form ing",
    "they walked fast",
    "they walking fast",
    "full",
    { total: 3, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 1 },
  ],
  [
    "wrong form es",
    "the box opens",
    "the boxes opens",
    "full",
    { total: 3, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 1 },
  ],
  [
    "completely different word",
    "the library",
    "the museum",
    "full",
    { total: 2, correct: 1, missing: 1, extra: 1, misspelled: 0, wrong_form: 0 },
  ],
  [
    "words level scores only the hidden words, in order",
    "The library opens at nine on weekdays",
    "weekdays library",
    "words",
    { total: 2, correct: 1, missing: 1, extra: 1, misspelled: 0, wrong_form: 0 },
  ],
  [
    "words level right",
    "The library opens at nine on weekdays",
    "library weekdays",
    "words",
    { total: 2, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "half level scores the second half",
    "one two three four",
    "three four",
    "half",
    { total: 2, correct: 2, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "half level one missing",
    "one two three four",
    "three",
    "half",
    { total: 2, correct: 1, missing: 1, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
  [
    "single word sentence",
    "Yes",
    "yes",
    "words",
    { total: 1, correct: 1, missing: 0, extra: 0, misspelled: 0, wrong_form: 0 },
  ],
];

test.each(ROWS)("f03_r21_scoring_table: %s", (_name, expected, typed, level, want) => {
  const { score } = scoreDictation(expected, typed, level);
  const { ratio, ...counts } = score;
  expect(counts).toEqual(want);
  expect(ratio).toBeCloseTo(want.total === 0 ? 0 : want.correct / want.total, 10);
});

test("f03_r21_scoring_table_marks_name_each_mistake", () => {
  const { marks } = scoreDictation("the green door opens", "the grean door now", "full");
  expect(marks.map((mark) => mark.kind)).toEqual([
    "correct",
    "misspelled",
    "correct",
    "extra",
    "missing",
  ]);
  expect(marks[1]).toMatchObject({ expected: "green", typed: "grean" });
});
