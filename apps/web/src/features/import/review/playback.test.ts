import { expect, test } from "vitest";

import { buildPlan } from "../../../test/fake-section";
import {
  cutOf,
  planOfRanges,
  playToSource,
  silencesOf,
  sourceToPlay,
  trialRanges,
} from "./playback";

const PLAN = buildPlan({
  sourceDuration: 612_000,
  start: 5000,
  end: 600_000,
  silences: [{ at: 300_000, duration: 3000 }],
});

test("f01_r06_playback_mapping", () => {
  expect(sourceToPlay(PLAN, 4000)).toBeNull();
  expect(sourceToPlay(PLAN, 5000)).toBe(0);
  expect(sourceToPlay(PLAN, 300_000)).toBe(295_000);
  expect(sourceToPlay(PLAN, 300_500)).toBe(298_500);
  expect(sourceToPlay(PLAN, 600_001)).toBeNull();

  expect(playToSource(PLAN, 0)).toBe(5000);
  expect(playToSource(PLAN, 294_999)).toBe(299_999);
  expect(playToSource(PLAN, 296_000)).toBe(300_000);
  expect(playToSource(PLAN, 298_500)).toBe(300_500);
  for (const source of [5000, 120_000, 299_999, 300_500, 599_999]) {
    const play = sourceToPlay(PLAN, source);
    expect(play === null ? null : playToSource(PLAN, play)).toBe(source);
  }

  expect(cutOf(PLAN)).toEqual({ start_ms: 5000, end_ms: 600_000 });
  expect(silencesOf(PLAN)).toEqual([{ at_source_ms: 300_000, duration_ms: 3000 }]);
});

test("f01_r06_playback_plan_without_cut_gives_the_whole_part", () => {
  const plain = buildPlan({ sourceDuration: 90_000, start: 0, end: 90_000, silences: [] });
  expect(cutOf(plain)).toEqual({ start_ms: 0, end_ms: 90_000 });
  expect(silencesOf(plain)).toEqual([]);
  expect(sourceToPlay(plain, 1234)).toBe(1234);
  const atEnd = buildPlan({
    sourceDuration: 90_000,
    start: 0,
    end: 90_000,
    silences: [{ at: 90_000, duration: 2000 }],
  });
  expect(silencesOf(atEnd)).toEqual([{ at_source_ms: 90_000, duration_ms: 2000 }]);
});

test("f01_r06_trial_ranges_and_temporary_plans", () => {
  expect(trialRanges(20_000, 600_000)).toEqual([
    { start_ms: 20_000, end_ms: 24_000 },
    { start_ms: 596_000, end_ms: 600_000 },
  ]);
  expect(trialRanges(0, 6000)).toEqual([{ start_ms: 0, end_ms: 6000 }]);
  const plan = planOfRanges(trialRanges(20_000, 600_000), 612_000);
  expect(plan.play_duration_ms).toBe(8000);
  expect(plan.segments.map((s) => s.play_start_ms)).toEqual([0, 4000]);
});
