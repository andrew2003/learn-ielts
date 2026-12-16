import { renderHook } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";

import { installFakeAudio } from "../../../test/fake-audio";
import type { FakeAudioControl } from "../../../test/fake-audio";
import { useSegmentPlayer } from "./use-segment-player";

let audio: FakeAudioControl;

afterEach(() => {
  audio.restore();
});

test("f03_r14_the_player_still_plays_after_effects_run_twice", async () => {
  audio = installFakeAudio();
  const links = [{ part: 1, url: "https://files.test/1.mp3" }];
  const { result } = renderHook(() => useSegmentPlayer({ links }), { reactStrictMode: true });
  await result.current.player.playSegment({ part: 1, startMs: 0, endMs: 1000 });
  expect(audio.elements.at(-1)?.paused).toBe(false);
});
