import { expect, test } from "vitest";

import { FakeAudio } from "../../../test/fake-audio";
import { listeningKeyOf, toolKeyOf } from "./use-listening-keys";
import { SegmentPlayer } from "./segment-player";
import type { PlayerEnv } from "./segment-player";

function first(list: FakeAudio[]): FakeAudio {
  const found = list[0];
  if (found === undefined) {
    throw new Error("no element");
  }
  return found;
}

function setup() {
  const elements: FakeAudio[] = [];
  const frames: (() => void)[] = [];
  const env: PlayerEnv = {
    createAudio: () => {
      const element = new FakeAudio();
      elements.push(element);
      return element;
    },
    requestFrame: (run) => frames.push(run),
    cancelFrame: () => undefined,
  };
  let linkErrors = 0;
  const player = new SegmentPlayer(env, () => {
    linkErrors += 1;
  });
  player.load([
    { part: 1, url: "https://media.test/p1.mp3" },
    { part: 2, url: "https://media.test/p2.mp3" },
  ]);
  const frame = () => {
    for (const run of frames.splice(0)) {
      run();
    }
  };
  return { player, elements, frame, errors: () => linkErrors };
}

test("f03_r02_segment_player_basics_plays_a_segment_and_stops_at_its_end", async () => {
  const { player, elements, frame } = setup();
  await player.playSegment({ part: 1, startMs: 12_400, endMs: 15_100 });
  expect(elements[0]?.currentTime).toBeCloseTo(12.4);
  expect(player.state.playing).toBe(true);
  first(elements).currentTime = 15.2;
  frame();
  expect(player.state.playing).toBe(false);
  expect(elements[0]?.paused).toBe(true);
});

test("f03_r02_segment_player_basics_loops_back_to_a_by_position", async () => {
  const { player, elements, frame } = setup();
  await player.playSegment({ part: 1, startMs: 1000, endMs: 2000 }, { loop: true });
  for (let cycle = 0; cycle < 500; cycle += 1) {
    first(elements).currentTime = 2.01;
    frame();
    expect(elements[0]?.currentTime).toBeCloseTo(1, 3);
  }
  expect(player.state.playing).toBe(true);
  expect(player.state.loop).toEqual({ a: 1000, b: 2000 });
});

test("f03_r02_segment_player_basics_rate_seek_parts_and_dispose", async () => {
  const { player, elements } = setup();
  await player.play();
  player.setRate(0.5);
  expect(elements[0]?.playbackRate).toBe(0.5);
  expect(elements[0]?.preservesPitch).toBe(true);
  player.seek(2, 3000);
  expect(elements[1]?.currentTime).toBe(3);
  expect(elements[0]?.paused).toBe(true);
  expect(elements[1]?.playbackRate).toBe(0.5);
  player.seekBy(-3000);
  expect(elements[1]?.currentTime).toBe(0);
  player.dispose();
  expect(elements[1]?.paused).toBe(true);
});

test("f03_r02_segment_player_basics_a_failing_link_is_reported_and_new_links_resume", async () => {
  const { player, elements, errors } = setup();
  await player.play();
  first(elements).currentTime = 7;
  first(elements).emit("error");
  expect(errors()).toBe(1);
  expect(player.state.error).toBe(true);
  player.load([{ part: 1, url: "https://media.test/p1b.mp3" }]);
  expect(elements[0]?.src).toBe("https://media.test/p1b.mp3");
  expect(elements[0]?.currentTime).toBe(7);
  expect(player.state.error).toBe(false);
});

test("f03_r02_segment_player_basics_keys_ignore_fields_and_modifiers", () => {
  const press = (init: KeyboardEventInit, target: HTMLElement = document.body) => {
    const event = new KeyboardEvent("keydown", { ...init, bubbles: true });
    Object.defineProperty(event, "target", { value: target });
    return listeningKeyOf(event);
  };
  expect(press({ key: " " })).toBe("toggle");
  expect(press({ key: "ArrowLeft" })).toBe("back");
  expect(press({ key: "ArrowRight" })).toBe("forward");
  expect(press({ key: "a" })).toBe("setA");
  expect(press({ key: "B" })).toBe("setB");
  expect(press({ key: "[" })).toBe("slower");
  expect(press({ key: "]" })).toBe("faster");
  expect(press({ key: "a", ctrlKey: true })).toBeNull();
  expect(press({ key: "a", metaKey: true })).toBeNull();
  expect(press({ key: "a", altKey: true })).toBeNull();
  expect(press({ key: "a" }, document.createElement("input"))).toBeNull();
  expect(press({ key: "a" }, document.createElement("textarea"))).toBeNull();
  expect(press({ key: "x" })).toBeNull();
});

test("f03_r02_loop_does_not_drift_at_half_and_double_speed", async () => {
  for (const rate of [0.5, 2]) {
    const { player, elements, frame } = setup();
    player.setRate(rate);
    await player.playSegment({ part: 1, startMs: 4000, endMs: 6500 }, { loop: true });
    for (let cycle = 0; cycle < 500; cycle += 1) {
      first(elements).currentTime = 6.5 + (rate === 2 ? 0.08 : 0.01);
      frame();
      expect(Math.abs(first(elements).currentTime * 1000 - 4000)).toBeLessThanOrEqual(1);
      if (cycle === 250) {
        player.setRate(rate === 2 ? 0.5 : 2);
      }
    }
    expect(player.state.loop).toEqual({ a: 4000, b: 6500 });
    expect(first(elements).playbackRate).toBe(rate === 2 ? 0.5 : 2);
  }
});

test("f03_r02_loop_near_the_end_of_the_audio_restarts_at_a_when_the_audio_ends", async () => {
  const { player, elements } = setup();
  player.load([{ part: 1, url: "https://media.test/p1.mp3" }]);
  await player.playSegment({ part: 1, startMs: 9000, endMs: 9990 }, { loop: true });
  first(elements).currentTime = 10;
  first(elements).emit("ended");
  expect(first(elements).currentTime).toBeCloseTo(9);
  expect(first(elements).paused).toBe(false);
  expect(player.state.ended).toBe(false);
});

test("f03_r02_tool_keys_add_sentence_moves_repeat_and_help", () => {
  const press = (key: string) => {
    const event = new KeyboardEvent("keydown", { key, bubbles: true });
    Object.defineProperty(event, "target", { value: document.body });
    return toolKeyOf(event);
  };
  expect(press("ArrowUp")).toBe("previous");
  expect(press("ArrowDown")).toBe("next");
  expect(press("R")).toBe("repeat");
  expect(press("?")).toBe("help");
  expect(press(" ")).toBe("toggle");
  const bar = new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true });
  Object.defineProperty(bar, "target", { value: document.body });
  expect(listeningKeyOf(bar)).toBeNull();
});
