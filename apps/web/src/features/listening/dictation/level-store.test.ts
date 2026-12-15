import { beforeEach, expect, test } from "vitest";

import { applySaved, chooseLevel, effectiveLevel, levelKey, readLevel } from "./level-store";

beforeEach(() => {
  localStorage.clear();
});

test("f03_r13_level_defaults_follow_the_server_and_the_learner_can_override_first_time_is_words", () => {
  expect(effectiveLevel(readLevel(localStorage, "u1"))).toBe("words");
});

test("f03_r13_level_defaults_follow_the_server_and_the_learner_can_override_raise_note_and_undo", () => {
  const { state, note } = applySaved(localStorage, "u1", { next_level: "half", change: "raise" });
  expect(effectiveLevel(state)).toBe("half");
  expect(note).toEqual({ change: "raise", level: "half", previous: "words" });
  chooseLevel(localStorage, "u1", note?.previous ?? "words");
  expect(effectiveLevel(readLevel(localStorage, "u1"))).toBe("words");
});

test("f03_r13_level_defaults_follow_the_server_and_the_learner_can_override_manual_choice_sticks_until_a_change", () => {
  chooseLevel(localStorage, "u1", "full");
  applySaved(localStorage, "u1", { next_level: "words", change: "keep" });
  expect(effectiveLevel(readLevel(localStorage, "u1"))).toBe("full");
  const { state } = applySaved(localStorage, "u1", { next_level: "half", change: "raise" });
  expect(effectiveLevel(state)).toBe("half");
});

test("f03_r13_level_defaults_follow_the_server_and_the_learner_can_override_key_is_per_user", () => {
  chooseLevel(localStorage, "u1", "full");
  expect(effectiveLevel(readLevel(localStorage, "u2"))).toBe("words");
  expect(localStorage.getItem(levelKey("u1"))).not.toBeNull();
  expect(levelKey("u1")).toBe("learn-ielts:dictation-level:v1:u1");
});
