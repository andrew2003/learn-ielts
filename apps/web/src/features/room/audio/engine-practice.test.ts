import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { FakeAudioContext } from "../../../test/fake-web-audio";
import { WebAudioExam } from "./engine";
import { buildTimeline } from "./plan";

function make() {
  const context = new FakeAudioContext();
  context.secondsOf = (bytes) => bytes / 1000;
  const audio = [1, 2].map((part) => ({
    part,
    media_id: `m${String(part)}`,
    duration_ms: 20_000,
    sha256: "",
  }));
  const engine = new WebAudioExam(context, buildTimeline(audio), (plan) =>
    Promise.resolve(new ArrayBuffer(plan.part * 20_000)),
  );
  return { context, engine };
}

async function settle(): Promise<void> {
  for (let i = 0; i < 8; i += 1) {
    await Promise.resolve();
  }
}

describe("practice additions of the audio engine", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  test("f02_r02_seek_moves_the_playhead_and_keeps_playing", async () => {
    const { context, engine } = make();
    await engine.start(0);
    await settle();
    context.advance(0.1 + 5);
    expect(Math.round(engine.positionMs())).toBe(5000);
    await engine.seek(2000);
    await settle();
    expect(engine.positionMs()).toBe(2000);
    context.advance(0.1 + 1);
    expect(Math.round(engine.positionMs())).toBe(3000);
    engine.stop();
    await engine.seek(9000);
    expect(engine.positionMs()).toBe(9000);
    await engine.seek(999_999);
    expect(engine.positionMs()).toBe(40_000);
    engine.stop();
  });

  test("f02_r02_rate_keeps_the_position_and_scales_the_clock", async () => {
    const { context, engine } = make();
    await engine.start(0);
    await settle();
    context.advance(0.1 + 4);
    await engine.setRate(0.5);
    await settle();
    expect(Math.round(engine.positionMs())).toBe(4000);
    context.advance(0.1 + 2);
    expect(Math.round(engine.positionMs())).toBe(5000);
    const last = context.sources.at(-1);
    expect(last?.playbackRate.value).toBe(0.5);
    await engine.setRate(2);
    await settle();
    context.advance(0.1 + 1);
    expect(Math.round(engine.positionMs())).toBe(7000);
    engine.stop();
  });

  test("f02_r02_loop_does_not_drift_over_500_cycles_at_half_and_double_speed", async () => {
    for (const rate of [0.5, 2]) {
      const { context, engine } = make();
      await engine.setRate(rate);
      await engine.start(0);
      await settle();
      engine.setLoop(2000, 4000);
      await engine.seek(2000);
      await settle();
      const decodedBefore = context.decoded.length;
      for (let cycle = 0; cycle < 500; cycle += 1) {
        expect(Math.abs(engine.positionMs() - 2000)).toBeLessThanOrEqual(1);
        context.advance(0.1 + 2 / rate + 0.01);
        await vi.advanceTimersByTimeAsync(25);
        await settle();
      }
      expect(Math.abs(engine.positionMs() - 2000)).toBeLessThanOrEqual(1);
      expect(context.decoded.length).toBe(decodedBefore);
      engine.stop();
    }
  });

  test("f02_r02_exam_playback_is_unchanged_without_the_new_calls", async () => {
    const { context, engine } = make();
    await engine.start(0);
    await settle();
    expect(context.sources.every((source) => source.playbackRate.value === 1)).toBe(true);
    context.advance(10.1);
    expect(Math.round(engine.positionMs())).toBe(10_000);
    engine.stop();
  });
});
