import { expect, test } from "vitest";

import type { TranscriptSentence } from "../../../api/learning";
import {
  initialToolState,
  loopRange,
  neighbour,
  orderSentences,
  toolReducer,
} from "./sentence-state";

const make = (id: string, part: number, index: number, start: number): TranscriptSentence => ({
  id,
  part,
  index,
  text: id,
  speaker: null,
  start_ms: start,
  end_ms: start + 1000,
  question_numbers: [],
});
const all = orderSentences([
  make("s3", 1, 2, 5000),
  make("s1", 1, 0, 1000),
  make("s2", 1, 1, 3000),
  make("p2", 2, 0, 500),
]);

test("f03_r02_sentences_are_ordered_by_part_then_index", () => {
  expect(all.map((s) => s.id)).toEqual(["s1", "s2", "s3", "p2"]);
});

test("f03_r02_play_one_sentence_and_repeat_neighbours_stop_at_the_ends", () => {
  expect(neighbour(all, "s2", 1)?.id).toBe("s3");
  expect(neighbour(all, "s2", -1)?.id).toBe("s1");
  expect(neighbour(all, "s1", -1)).toBeUndefined();
  expect(neighbour(all, "p2", 1)).toBeUndefined();
  expect(neighbour(all, null, 1)?.id).toBe("s1");
});

test("f03_r02_ab_loop_across_sentences_in_one_part_reducer", () => {
  let state = toolReducer(initialToolState, { type: "select", id: "s1" });
  state = toolReducer(state, { type: "setA", sentences: all });
  state = toolReducer(state, { type: "select", id: "s3" });
  state = toolReducer(state, { type: "setB", sentences: all });
  expect(state.problem).toBeNull();
  expect(loopRange(all, state.aId, state.bId)).toEqual({
    range: { part: 1, startMs: 1000, endMs: 6000 },
  });
  const cleared = toolReducer(state, { type: "clearLoop" });
  expect(cleared.aId).toBeNull();
  expect(cleared.bId).toBeNull();
});

test("f03_r02_ab_loop_across_sentences_in_one_part_refuses_other_parts_and_reversed_points", () => {
  let state = toolReducer(initialToolState, { type: "select", id: "s2" });
  state = toolReducer(state, { type: "setA", sentences: all });
  const other = toolReducer(toolReducer(state, { type: "select", id: "p2" }), {
    type: "setB",
    sentences: all,
  });
  expect(other.problem).toBe("DIFFERENT_PARTS");
  expect(other.bId).toBeNull();
  const reversed = toolReducer(toolReducer(state, { type: "select", id: "s1" }), {
    type: "setB",
    sentences: all,
  });
  expect(reversed.problem).toBe("B_BEFORE_A");
});

test("f03_r02_selecting_another_sentence_ends_a_finished_loop_but_keeps_a_lone_a", () => {
  let state = toolReducer(initialToolState, { type: "select", id: "s1" });
  state = toolReducer(state, { type: "setA", sentences: all });
  expect(toolReducer(state, { type: "select", id: "s2" }).aId).toBe("s1");
  state = toolReducer(toolReducer(state, { type: "select", id: "s2" }), {
    type: "setB",
    sentences: all,
  });
  expect(toolReducer(state, { type: "select", id: "s3" }).aId).toBeNull();
});
