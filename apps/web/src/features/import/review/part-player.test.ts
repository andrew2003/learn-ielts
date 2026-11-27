import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { FakeAudio } from "../../../test/fake-audio";
import { buildPlan } from "../../../test/fake-section";
import { PartPlayer } from "./part-player";
import { planOfRanges } from "./playback";

const FILES = [
  { fileId: "a", durationMs: 100_000 },
  { fileId: "b", durationMs: 100_000 },
];
const URLS = new Map([
  ["a", "https://files.test/a"],
  ["b", "https://files.test/b"],
]);
const PLAN = buildPlan({
  sourceDuration: 200_000,
  start: 0,
  end: 200_000,
  silences: [{ at: 50_000, duration: 4000 }],
});

let element: FakeAudio;
let failed = 0;

function makePlayer(): PartPlayer {
  const player = new PartPlayer({
    createAudio: () => {
      element = new FakeAudio();
      return element;
    },
    onLinkFailed: () => {
      failed += 1;
    },
  });
  player.configure(FILES, PLAN);
  player.setUrls(URLS);
  return player;
}

beforeEach(() => {
  vi.useFakeTimers();
  failed = 0;
});
afterEach(() => {
  vi.useRealTimers();
});

test("f01_r06_player_walks_segments", () => {
  const player = makePlayer();
  player.play();
  expect(element.src).toBe("https://files.test/a");
  expect(element.currentTime).toBe(0);
  expect(element.paused).toBe(false);
  expect(element.preservesPitch).toBe(true);

  element.at(30);
  expect(player.getSnapshot().playMs).toBe(30_000);
  element.at(50);
  expect(element.paused).toBe(true);
  expect(player.getSnapshot()).toMatchObject({ playing: true, playMs: 50_000 });

  vi.advanceTimersByTime(2000);
  expect(player.getSnapshot().playMs).toBe(52_000);
  vi.advanceTimersByTime(2000);
  expect(element.paused).toBe(false);
  expect(element.currentTime).toBe(50);
  expect(player.getSnapshot().playMs).toBe(54_000);

  element.at(100);
  expect(element.src).toBe("https://files.test/b");
  expect(element.currentTime).toBe(0);
  element.at(20);
  expect(player.getSnapshot()).toMatchObject({ playMs: 54_000 + 70_000, sourceMs: 120_000 });

  element.at(100);
  expect(player.getSnapshot()).toMatchObject({ playing: false, playMs: 204_000 });
  expect(element.paused).toBe(true);
  expect(failed).toBe(0);
});

test("f01_r06_silence_is_shorter_at_double_speed", () => {
  const player = makePlayer();
  player.setRate(2);
  player.play();
  expect(element.playbackRate).toBe(2);
  element.at(50);
  expect(element.paused).toBe(true);
  vi.advanceTimersByTime(1900);
  expect(element.paused).toBe(true);
  vi.advanceTimersByTime(200);
  expect(element.paused).toBe(false);
  expect(player.getSnapshot().rate).toBe(2);
});

test("f01_r06_pause_in_silence_keeps_the_place_and_resumes", () => {
  const player = makePlayer();
  player.play();
  element.at(50);
  vi.advanceTimersByTime(1000);
  player.pause();
  expect(player.getSnapshot()).toMatchObject({ playing: false, playMs: 51_000 });
  vi.advanceTimersByTime(10_000);
  expect(player.getSnapshot().playMs).toBe(51_000);
  player.play();
  vi.advanceTimersByTime(3000);
  expect(element.paused).toBe(false);
});

test("f01_r06_trial_plays_two_ranges_then_goes_back", () => {
  const player = makePlayer();
  player.seek(10_000);
  const trial = planOfRanges(
    [
      { start_ms: 20_000, end_ms: 24_000 },
      { start_ms: 96_000, end_ms: 100_000 },
    ],
    200_000,
  );
  player.playTemp(trial, "trial", null);
  expect(player.getSnapshot().mode).toBe("trial");
  expect(element.currentTime).toBe(20);
  element.at(24);
  expect(element.currentTime).toBe(96);
  element.at(100);
  expect(player.getSnapshot()).toMatchObject({ mode: "main", playing: false, playMs: 10_000 });
  expect(element.paused).toBe(true);
});

test("f01_r06_stop_ends_a_trial_at_once", () => {
  const player = makePlayer();
  player.playTemp(planOfRanges([{ start_ms: 20_000, end_ms: 28_000 }], 200_000), "trial", null);
  element.at(22);
  player.stop();
  expect(player.getSnapshot()).toMatchObject({ mode: "main", playing: false });
  expect(element.paused).toBe(true);
});

test("f01_r06_a_dead_link_asks_for_a_new_one_and_keeps_the_place", () => {
  const player = makePlayer();
  player.play();
  element.at(20);
  element.emit("error");
  expect(failed).toBe(1);
  player.setUrls(
    new Map([
      ["a", "https://files.test/a?v=2"],
      ["b", "https://files.test/b?v=2"],
    ]),
  );
  expect(element.src).toBe("https://files.test/a?v=2");
  expect(element.currentTime).toBe(20);
  expect(element.paused).toBe(false);
});
