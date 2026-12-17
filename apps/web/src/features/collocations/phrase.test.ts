import { describe, expect, test } from "vitest";

import { isAccepted, isClose, phraseInSentence, rangesInSentence, typed, words } from "./phrase";

function blanked(phrase: string, sentence: string): string | null {
  const ranges = rangesInSentence(phrase, sentence);
  if (ranges === null) {
    return null;
  }
  return [...ranges]
    .reverse()
    .reduce((text, [from, to]) => `${text.slice(0, from)}____${text.slice(to)}`, sentence);
}

describe("f07_r24_the_matched_words_are_found", () => {
  test.each([
    ["take a decision", "She took the decision."],
    ["make progress", "They are making good progress."],
    ["stop smoking", "He stopped smoking."],
    ["carry a bag", "She carried two bags."],
    ["children's book", "A children\u2019s book."],
  ])("%s is in the sentence", (phrase, sentence) => {
    expect(phraseInSentence(phrase, sentence)).toBe(true);
  });

  test("a phrase that is not there is not found", () => {
    expect(phraseInSentence("the a", "The a.")).toBe(false);
    expect(phraseInSentence("very very", "It is very good.")).toBe(false);
    expect(phraseInSentence("heavy rain", "Heavy traffic.")).toBe(false);
    expect(rangesInSentence("heavy rain", "Heavy traffic.")).toBeNull();
    expect(rangesInSentence("the a", "The a.")).toBeNull();
    expect(words("'quoted' don't")).toEqual(["quoted", "don't"]);
  });

  test.each([
    ["make progress", "We made good progress.", "We ____ good ____."],
    ["take a decision", "She took the decision.", "She ____ the ____."],
    [
      "children's book",
      "Café: a CHILDREN\u2019S Book \u2014 hay.",
      "Café: a ____ ____ \u2014 hay.",
    ],
    ["visit a café", "We visit a café today.", "We ____ a ____ today."],
    [
      "make progress",
      "I made a cake and then we made progress.",
      "I made a cake and then we ____ ____.",
    ],
    ["make progress", "Make progress, keep making progress.", "____ ____, keep ____ ____."],
    ["make progress", "Progress was made.", "____ was ____."],
  ])("the words of %s are where they are", (phrase, sentence, expected) => {
    expect(blanked(phrase, sentence)).toBe(expected);
  });
});

test("f07_r24_every_accepted_form_is_right", () => {
  const accepted = ["make progress", "make headway"];
  for (const value of ["Make  Headway", "make progress.", "  MAKE PROGRESS!? "]) {
    expect(isAccepted(value, accepted), value).toBe(true);
  }
  expect(isAccepted("children\u2019s book", ["children's book"])).toBe(true);
  expect(isAccepted("progress", accepted)).toBe(false);
  expect(typed("  Make\tProgress . ")).toBe("make progress");
});

test("one edit away is close", () => {
  for (const value of ["make progres", "make porgress", "make progresss"]) {
    expect(isClose(value, ["make progress"]), value).toBe(true);
  }
  expect(isClose("make progress", ["make progress"])).toBe(false);
  expect(isClose("made progres", ["make progress"])).toBe(false);
});
