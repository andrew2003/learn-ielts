import { expect, test } from "vitest";

import { initialFacts, reduceFacts, toFacts, MAX_REPLAYS } from "./diagnosis-state";

test("f03_r22_reducer_collects_facts_without_react", () => {
  let state = initialFacts();
  state = reduceFacts(state, { type: "know", word: "library", known: false });
  state = reduceFacts(state, { type: "replayed" });
  state = reduceFacts(state, { type: "replayed" });
  state = reduceFacts(state, { type: "speed", speed: 0.5 });
  state = reduceFacts(state, { type: "shown" });
  state = reduceFacts(state, { type: "answered", text: " nine " });
  expect(toFacts(state, ["library", "nine"])).toEqual({
    user_answer: "nine",
    replays: 2,
    speed: 0.5,
    keyword_checks: [
      { word: "library", known: false },
      { word: "nine", known: null },
    ],
    blank_reason: null,
    guessed: false,
  });
  expect(state.transcriptShownAfter).toBe(2);
});

test("f03_r22_reducer_counts_replays_up_to_the_limit_and_keeps_first_shown", () => {
  let state = initialFacts();
  for (let i = 0; i < MAX_REPLAYS + 5; i += 1) {
    state = reduceFacts(state, { type: "replayed" });
  }
  expect(state.replays).toBe(MAX_REPLAYS);
  state = reduceFacts(state, { type: "shown" });
  state = reduceFacts(state, { type: "replayed" });
  state = reduceFacts(state, { type: "shown" });
  expect(state.transcriptShownAfter).toBe(MAX_REPLAYS);
});

test("f03_r10_reducer_blank_reason_and_guess", () => {
  let state = initialFacts();
  state = reduceFacts(state, { type: "blank", reason: "NOT_IN_TIME" });
  state = reduceFacts(state, { type: "guessed", guessed: true });
  const facts = toFacts(state, []);
  expect(facts.blank_reason).toBe("NOT_IN_TIME");
  expect(facts.guessed).toBe(true);
  expect(facts.user_answer).toBeNull();
});
