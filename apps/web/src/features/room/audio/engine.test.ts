import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { FakeAudioContext } from "../../../test/fake-web-audio";
import { WebAudioExam } from "./engine";
import { buildTimeline } from "./plan";
import type { AttemptAudio } from "./types";

const entry = (part: number, duration_ms: number, extra: object = {}): AttemptAudio => ({
  part,
  media_id: `m${String(part)}`,
  duration_ms,
  sha256: "",
  ...extra,
});

/** The bytes of part N are N * 1000 long, and the fake decoder turns a byte count into seconds / 1000. */
function make(audio: AttemptAudio[]) {
  const context = new FakeAudioContext();
  context.secondsOf = (bytes) => bytes / 1000;
  const timeline = buildTimeline(audio);
  const engine = new WebAudioExam(context, timeline, (plan) =>
    Promise.resolve(new ArrayBuffer(plan.part * 1000)),
  );
  return { context, engine, timeline };
}

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i += 1) {
    await Promise.resolve();
  }
}

describe("web audio exam engine", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  test("f02_r16_parts_are_scheduled_back_to_back_on_the_context_clock", async () => {
    const withSilence = {
      segments: [
        {
          kind: "audio",
          source_start_ms: 1000,
          source_end_ms: 21_000,
          play_start_ms: 0,
          duration_ms: 20_000,
        },
        {
          kind: "silence",
          source_start_ms: 0,
          source_end_ms: 0,
          play_start_ms: 20_000,
          duration_ms: 3000,
        },
        {
          kind: "audio",
          source_start_ms: 21_000,
          source_end_ms: 41_000,
          play_start_ms: 23_000,
          duration_ms: 20_000,
        },
      ],
    };
    const { context, engine } = make([
      entry(1, 10_000),
      entry(2, 43_000, withSilence),
      entry(3, 10_000),
      entry(4, 10_000),
    ]);
    await engine.start(0);
    await settle();
    // Parts 1 and 2 are decoded and scheduled at once; nothing else is in memory.
    expect(engine.decodedParts()).toEqual([1, 2]);
    const t0 = context.scheduled[0]?.when ?? 0;
    const first = context.scheduled;
    expect(first.map((s) => s.when)).toEqual([t0, t0 + 10, t0 + 10 + 23]);
    expect(first[1]?.offset).toBe(1);
    expect(first[1]?.duration).toBe(20);
    // The silence scheduled nothing: the second audio piece starts 23 s into part 2, not 20 s.
    expect(first).toHaveLength(3);

    context.advance(5);
    await vi.advanceTimersByTimeAsync(250);
    await settle();
    expect(engine.decodedParts()).toEqual([1, 2]);

    context.advance(10);
    await vi.advanceTimersByTimeAsync(250);
    await settle();
    expect(engine.decodedParts()).toEqual([2, 3]);
    const third = context.scheduled.at(-1);
    expect(third?.when).toBe(t0 + 10 + 43);

    context.advance(45);
    await vi.advanceTimersByTimeAsync(250);
    await settle();
    expect(engine.decodedParts()).toEqual([3, 4]);
    expect(context.scheduled.at(-1)?.when).toBe(t0 + 10 + 43 + 10);
    expect(engine.decodedParts().length).toBeLessThanOrEqual(2);
    // The first part's nodes were let go.
    expect(context.sources[0]?.buffer).toBeNull();
    engine.stop();
  });

  test("end of the last part calls the ended callback once", async () => {
    const { context, engine } = make([entry(1, 2000), entry(2, 2000)]);
    const ended = vi.fn();
    engine.onEnded(ended);
    await engine.start(0);
    await settle();
    context.advance(3.9);
    await vi.advanceTimersByTimeAsync(250);
    expect(ended).not.toHaveBeenCalled();
    context.advance(0.5);
    await vi.advanceTimersByTimeAsync(250);
    await vi.advanceTimersByTimeAsync(500);
    expect(ended).toHaveBeenCalledTimes(1);
    expect(engine.positionMs()).toBe(4000);
  });

  test("suspend freezes the position and resume continues from the same place", async () => {
    const { context, engine } = make([entry(1, 60_000)]);
    await engine.start(0);
    await settle();
    context.advance(0.1);
    context.advance(20);
    const before = engine.positionMs();
    expect(before).toBeCloseTo(20_000, -1);
    await engine.suspend();
    context.advance(30);
    expect(engine.positionMs()).toBe(before);
    await engine.resume();
    context.advance(5);
    expect(engine.positionMs()).toBeCloseTo(before + 5000, -1);
  });

  test("start in the middle of a part skips what was already played", async () => {
    const { context, engine } = make([entry(1, 60_000), entry(2, 60_000)]);
    await engine.start(75_000);
    await settle();
    const first = context.scheduled[0];
    expect(first?.part).toBe(2000);
    expect(first?.offset).toBe(15);
    expect(first?.duration).toBe(45);
    expect(engine.decodedParts()).toEqual([2]);
    expect(engine.positionMs()).toBe(75_000);
  });

  test("a browser suspend is reported to the room", async () => {
    const { context, engine } = make([entry(1, 5000)]);
    const states: string[] = [];
    engine.onStateChange((state) => states.push(state));
    await engine.start(0);
    context.browserSuspends();
    expect(states).toEqual(["running", "suspended"]);
    expect(engine.contextState()).toBe("suspended");
  });
});
