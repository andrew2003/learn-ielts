import { describe, expect, test } from "vitest";

import {
  buildSession,
  checkAnswer,
  extractAccents,
  extractNames,
  extractNumbers,
  extractSpelling,
  extractTraps,
  nameHint,
  parseNumberWords,
} from "./extract";
import type { DrillItem, DrillSource } from "./extract";

function source(texts: string[], extra: Partial<DrillSource> = {}): DrillSource {
  return {
    sectionId: "s1",
    sectionTitle: "Cambridge 1",
    aiMade: false,
    accents: [],
    audioParts: [1, 2],
    sentences: texts.map((text, index) => ({
      id: `${extra.sectionId ?? "s1"}-${String(index)}`,
      part: 1,
      index,
      text,
      speaker: null,
      question_numbers: [],
      start_ms: index * 1000,
      end_ms: index * 1000 + 900,
    })),
    ...extra,
  };
}

const numberOf = (text: string) => {
  const item = extractNumbers(source([text]))[0];
  return item?.kind === "numbers" ? item.value : null;
};
const nameOf = (text: string) => {
  const item = extractNames(source([text]))[0];
  return item?.kind === "names" ? item.name : null;
};
const spelledOf = (text: string) => {
  const item = extractSpelling(source([text]))[0];
  return item?.kind === "spelling" ? item.word : null;
};
const trapOf = (text: string) => {
  const item = extractTraps(source([text]))[0];
  return item?.kind === "traps" ? { options: item.options, right: item.right } : null;
};

describe("numbers", () => {
  test.each([
    ["The fee is 25 pounds", 25],
    ["It costs twenty-five pounds", 25],
    ["There were one hundred and five guests", 105],
    ["We have 1,200 students", 1200],
    ["About a hundred people came", 100],
    ["It is fifteen hundred a year", 1500],
    ["Two thousand and six visitors came", 2006],
    ["Take 3 bags and 4 boxes", 3],
    ["Bring three and four of them", 3],
    ["It is 2.5 miles away", 2.5],
    ["Come at 9:30 tomorrow", null],
    ["We open on 3 May", null],
    ["It starts on May 3rd", null],
    ["The date is 12/05 then", null],
    ["Call 0800 123 456 today", null],
    ["The city has 5 million people", null],
    ["The twenty-first century began", null],
    ["Nothing to count here", null],
    ["Flight BA12 leaves soon", null],
    ["It was nine thirty then", null],
    ["The course lasts two and a half weeks.", null],
    ["The fee rose by two point five percent.", null],
    ["The tour starts at half past nine.", null],
    ["We close at quarter to six.", null],
    ["Doors open at a quarter past 7.", null],
    ["It costs 4 and a half pounds.", null],
    ["It takes twenty-two and a quarter hours", null],
    ["She ran three and three quarters miles", null],
    ["The ticket costs four pounds fifty.", null],
    ["That is 12 dollars 99 in total", null],
    ["The ticket costs four pounds and fifty pence.", null],
    ["It is 12 dollars and 50 cents.", null],
    ["About three quarters of them agreed.", null],
    ["Nearly two thirds voted yes", null],
    ["It is 4.5 miles from here", 4.5],
    ["The point is that five people came", 5],
    ["Half the group, about twelve people, left", 12],
    ["It costs four pounds in total", 4],
  ])("f03_r14_numbers_are_found_in_digits_and_words: %s", (text, value) => {
    expect(numberOf(text)).toBe(value);
  });

  test("f03_r14_numbers_accept_the_same_value_however_it_is_typed", () => {
    const item = extractNumbers(source(["The fee is 25 pounds"]))[0] as DrillItem;
    for (const right of ["twenty five", "Twenty-Five", "25", "25.0", " £25 "]) {
      expect(checkAnswer(item, right)).toBe(true);
    }
    for (const wrong of ["52", "", "twenty", "five and twenty"]) {
      expect(checkAnswer(item, wrong)).toBe(false);
    }
  });

  test.each([
    ["zero", 0],
    ["nineteen", 19],
    ["ninety nine", 99],
    ["three hundred and twelve", 312],
    ["nine hundred and ninety nine thousand nine hundred and ninety nine", 999999],
    ["a thousand", 1000],
    ["and", null],
    ["one two", null],
    ["hundred hundred", null],
    ["five apples", null],
  ])("f03_r14_number_words: %s", (words, value) => {
    expect(parseNumberWords(words)).toBe(value);
  });
});

describe("names", () => {
  test.each([
    ["Then Dr Hartley spoke", "Hartley"],
    ["Then Dr. Hartley spoke", "Hartley"],
    ["I think Brown is right", "Brown"],
    ["We visited Green's farm", "Green"],
    ["Please ask Mrs Okafor, then leave", "Okafor"],
    ["Monday we met in March", null],
    ["She speaks English and Australian slang", null],
    ["Hartley spoke first", null],
    ["It ended. Then they left", null],
    ["Well I'm sure of it", null],
    ["We saw the BBC there", null],
  ])("f03_r14_names_exclude_first_word_months_and_days: %s", (text, name) => {
    expect(nameOf(text)).toBe(name);
  });

  test("f03_r14_names_ignore_case_and_punctuation_and_give_a_hint", () => {
    const item = extractNames(source(["I think Brown, is right"]))[0] as DrillItem;
    expect(checkAnswer(item, "brown,")).toBe(true);
    expect(checkAnswer(item, "browne")).toBe(false);
    expect(nameHint("Brown")).toEqual({ first: "B", length: 5 });
  });

  test.each([
    [
      "My name is Sarah Hartley.",
      ["Sarah", "Hartley", "sarah hartley"],
      ["Susan", "Hartley Sarah", "name", ""],
    ],
    ["Sarah Hartley will meet you.", ["Sarah", "Sarah Hartley"], []],
    ["We went to London with Susan.", ["London", "Susan"], ["London Susan"]],
    ["Then Dr Hartley spoke.", ["Dr Hartley", "Dr. Hartley", "Hartley"], ["Dr", "Spoke"]],
  ])("f03_r14_names_accept_any_name_of_the_sentence: %s", (text, rights, wrongs) => {
    const item = extractNames(source([text]))[0] as DrillItem;
    for (const right of rights) {
      expect(checkAnswer(item, right), right).toBe(true);
    }
    for (const wrong of wrongs) {
      expect(checkAnswer(item, wrong), wrong).toBe(false);
    }
  });
});

describe("spelling", () => {
  test.each([
    ["It's B-R-O-W-N", "BROWN"],
    ["That is B R O W N, thanks", "BROWN"],
    ["Spelt B. R. O. W. N. please", "BROWN"],
    ["The code is K-I-M", "KIM"],
    ["Say a b c now", null],
    ["Then I A went", null],
    ["A B C D E F G H I J K L M", null],
    ["A B C D E F G H I J K L", "ABCDEFGHIJKL"],
    ["We like plan B. I said so", null],
    ["That's H-A-double R-I-S.", null],
    ["It's B-E-N-N-E-double T.", null],
    ["It is K-I, Triple L", null],
    ["A double room for B-R-O-W-N", "BROWN"],
  ])("f03_r14_spelling_runs_need_capital_letters: %s", (text, word) => {
    expect(spelledOf(text)).toBe(word);
  });

  test("f03_r14_spelling_answers_ignore_case_and_separators", () => {
    const item = extractSpelling(source(["It's B-R-O-W-N"]))[0] as DrillItem;
    for (const right of ["brown", "b.r.o.w.n", "B R O W N", "b-r-o-w-n"]) {
      expect(checkAnswer(item, right)).toBe(true);
    }
    expect(checkAnswer(item, "browm")).toBe(false);
  });
});

describe("traps", () => {
  test.each([
    ["Tuesday, sorry, Wednesday", "Tuesday", "Wednesday"],
    ["On Friday, no, on Monday", "On Friday", "on Monday"],
    ["Room ten — I mean room twelve.", "Room ten", "room twelve"],
    ["Fifty pounds, actually sixty pounds", "Fifty pounds", "sixty pounds"],
    ["The blue one, oh, the red one", "The blue one", "the red one"],
    ["Yes. Two nights, no, sorry, three nights", "Two nights", "three nights"],
    ["Platform six, wait, platform seven!", "Platform six", "platform seven"],
    ["By bus, rather, by train", "By bus", "by train"],
  ])("f03_r14_traps_need_a_cue_and_short_sides: %s", (text, before, after) => {
    expect(trapOf(text)).toEqual({ options: [before, after], right: after });
    const item = extractTraps(source([text]))[0] as DrillItem;
    expect(checkAnswer(item, after)).toBe(true);
    expect(checkAnswer(item, before)).toBe(false);
  });

  test.each([
    "It was, actually, the best film of the year we saw",
    "We will meet on the second floor, sorry, third",
    "There is no time today",
    "Tuesday or Wednesday, perhaps",
    "Sorry, Wednesday",
    "Tuesday, sorry",
    "Tuesday, sorry, Tuesday",
    "Tuesday. Sorry, Wednesday",
    "Thanks, no problem.",
    "Yes, actually, I do.",
    "Well, actually, yes.",
    "Thank you, sorry, what",
    "Oh well, actually, maybe",
    "Take your time, no worries",
    "Not for me, no thanks",
    "Of course, no need to book.",
    "I see, no idea at all",
  ])("f03_r14_traps_skip: %s", (text) => {
    expect(trapOf(text)).toBeNull();
  });
});

describe("accents", () => {
  const long = "this sentence has at least six words in it";
  const labelled = (sectionId: string, value: string, by: "user" | "ai" | "import" = "ai") =>
    source([long, "too short here"], {
      sectionId,
      accents: [{ part: 1, value, source: by }],
    });

  test("f03_r14_accents_use_the_labels_and_need_two_of_them", () => {
    const items = [
      ...extractAccents(labelled("s1", "british", "user")),
      ...extractAccents(labelled("s2", "american")),
    ];
    expect(items.map((item) => item.kind === "accents" && [item.accent, item.labelSource])).toEqual(
      [
        ["british", "user"],
        ["american", "ai"],
      ],
    );
    expect(checkAnswer(items[0] as DrillItem, "british")).toBe(true);
    expect(checkAnswer(items[0] as DrillItem, "american")).toBe(false);
    expect(extractAccents(source([long]))).toEqual([]);
    expect(extractAccents(labelled("s3", "scottish"))).toEqual([]);
  });
});

describe("session", () => {
  const sentences = (count: number) =>
    Array.from({ length: count }, (_, n) => `The fee is ${String(n + 10)} pounds`);
  const manyParts = (count: number) => {
    const base = source(sentences(count));
    return extractNumbers({
      ...base,
      audioParts: Array.from({ length: count }, (_, n) => n),
      sentences: base.sentences.map((sentence, n) => ({ ...sentence, part: Math.floor(n / 2) })),
    });
  };
  const ids = (items: DrillItem[]) => items.map((item) => item.sentenceId);

  test("f03_r14_session_is_seeded_and_bounded", () => {
    const items = manyParts(30);
    const first = buildSession(items, 7);
    expect(ids(buildSession(items, 7))).toEqual(ids(first));
    expect(ids(buildSession(items, 8))).not.toEqual(ids(first));
    expect(first).toHaveLength(10);
    expect(new Set(ids(first)).size).toBe(10);
    expect(buildSession(manyParts(2), 1)).toEqual([]);
    expect(buildSession([...manyParts(4), ...manyParts(4)], 1)).toHaveLength(4);
  });

  test("f03_r14_session_takes_at_most_two_sentences_of_a_part", () => {
    const items = extractNumbers(source(sentences(9)));
    const two = [...items, ...extractNumbers(source(sentences(9), { sectionId: "s2" }))];
    expect(buildSession(two, 1)).toHaveLength(4);
  });

  test("f03_r14_session_of_few_parts_is_filled_up_to_the_minimum_only", () => {
    const items = extractNumbers(source(sentences(9)));
    const session = buildSession(items, 1);
    expect(session).toHaveLength(3);
    expect(new Set(ids(session)).size).toBe(3);
    expect(buildSession(items.slice(0, 3), 1)).toHaveLength(3);
    expect(buildSession(items.slice(0, 2), 1)).toEqual([]);
    expect(buildSession([...items.slice(0, 2), ...items.slice(0, 2)], 1)).toEqual([]);
  });

  test("f03_r14_trap_choices_are_not_always_in_the_same_order", () => {
    const items = extractTraps(source(["Tuesday, sorry, Wednesday"]));
    const others = ["b", "c"].flatMap((sectionId) =>
      extractTraps(source(["Tuesday, sorry, Wednesday"], { sectionId })),
    );
    const orders = new Set(
      Array.from({ length: 20 }, (_, seed) =>
        buildSession([...items, ...others], seed)
          .map((item) => (item.kind === "traps" ? item.options[0] : ""))
          .join(),
      ),
    );
    expect(orders.size).toBeGreaterThan(1);
  });

  test("f03_r14_sentences_without_audio_give_no_item", () => {
    expect(extractNumbers(source(sentences(3), { audioParts: [2] }))).toEqual([]);
  });
});
