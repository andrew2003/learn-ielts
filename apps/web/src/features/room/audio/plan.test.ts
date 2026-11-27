import { describe, expect, test } from "vitest";

import { buildTimeline, partIndexAt } from "./plan";
import type { AttemptAudio } from "./types";

const entry = (part: number, duration_ms: number, extra: object = {}): AttemptAudio => ({
  part,
  media_id: `0192f9a0-0000-7000-8000-00000000000${String(part)}`,
  duration_ms,
  sha256: "x",
  ...extra,
});

describe("exam timeline", () => {
  test("f03_r08_timeline_follows_the_plan", () => {
    const cut = {
      segments: [
        {
          kind: "audio",
          source_start_ms: 5000,
          source_end_ms: 35_000,
          play_start_ms: 0,
          duration_ms: 30_000,
        },
        {
          kind: "silence",
          source_start_ms: 0,
          source_end_ms: 0,
          play_start_ms: 30_000,
          duration_ms: 3000,
        },
        {
          kind: "audio",
          source_start_ms: 35_000,
          source_end_ms: 65_000,
          play_start_ms: 33_000,
          duration_ms: 30_000,
        },
      ],
    };
    const timeline = buildTimeline([
      entry(2, 63_000, cut),
      entry(1, 60_000),
      entry(4, 10_000),
      entry(3, 20_000),
    ]);
    expect(timeline.parts.map((p) => [p.part, p.startMs, p.endMs])).toEqual([
      [1, 0, 60_000],
      [2, 60_000, 123_000],
      [3, 123_000, 143_000],
      [4, 143_000, 153_000],
    ]);
    expect(timeline.totalMs).toBe(153_000);
    expect(timeline.parts[0]?.segments).toEqual([
      {
        kind: "audio",
        source_start_ms: 0,
        source_end_ms: 60_000,
        play_start_ms: 0,
        duration_ms: 60_000,
      },
    ]);
    expect(timeline.parts[1]?.segments.map((s) => s.kind)).toEqual(["audio", "silence", "audio"]);
    expect(timeline.parts[1]?.segments[2]?.play_start_ms).toBe(33_000);
    expect(partIndexAt(timeline, 0)).toBe(0);
    expect(partIndexAt(timeline, 59_999)).toBe(0);
    expect(partIndexAt(timeline, 60_000)).toBe(1);
    expect(partIndexAt(timeline, 999_999)).toBe(3);
  });

  test("a malformed segments field is ignored and the part plays as one piece", () => {
    const timeline = buildTimeline([entry(1, 1000, { segments: [{ kind: "audio" }] })]);
    expect(timeline.parts[0]?.segments).toHaveLength(1);
  });
});
