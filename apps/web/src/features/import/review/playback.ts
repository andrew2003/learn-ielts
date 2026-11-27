import type { PlaybackPlan } from "../../../api/content";

type Segment = PlaybackPlan["segments"][number];

export interface Silence {
  at_source_ms: number;
  duration_ms: number;
}

const audioOf = (plan: PlaybackPlan): Segment[] =>
  plan.segments.filter((segment) => segment.kind === "audio");

/** The time the learner hears for a position of the source, or `null` when it is cut away. */
export function sourceToPlay(plan: PlaybackPlan, sourceMs: number): number | null {
  for (const segment of audioOf(plan)) {
    const from = segment.source_start_ms ?? 0;
    const to = segment.source_end_ms ?? from;
    if (sourceMs >= from && sourceMs <= to) {
      return segment.play_start_ms + (sourceMs - from);
    }
  }
  return null;
}

/** The source position of a play time; inside a silence it is where the silence sits. */
export function playToSource(plan: PlaybackPlan, playMs: number): number {
  const [first] = audioOf(plan);
  let silenceAt: number | null = null;
  for (const [index, segment] of plan.segments.entries()) {
    const end = segment.play_start_ms + segment.duration_ms;
    if (playMs < segment.play_start_ms || playMs >= end) {
      continue;
    }
    if (segment.kind === "audio") {
      return (segment.source_start_ms ?? 0) + (playMs - segment.play_start_ms);
    }
    const after = plan.segments.slice(index + 1).find((entry) => entry.kind === "audio");
    silenceAt = after?.source_start_ms ?? first?.source_start_ms ?? 0;
  }
  if (silenceAt !== null) {
    return silenceAt;
  }
  const last = audioOf(plan).at(-1);
  return last?.source_end_ms ?? 0;
}

/** The part of the source that is kept: the whole of it when nothing is cut. */
export function cutOf(plan: PlaybackPlan): { start_ms: number; end_ms: number } {
  const audio = audioOf(plan);
  const first = audio[0];
  const last = audio.at(-1);
  if (first === undefined || last === undefined) {
    return { start_ms: 0, end_ms: plan.source_duration_ms };
  }
  return { start_ms: first.source_start_ms ?? 0, end_ms: last.source_end_ms ?? 0 };
}

/** Each silence sits before the audio that follows it, or at the end of the last audio. */
export function silencesOf(plan: PlaybackPlan): Silence[] {
  const found: Silence[] = [];
  const end = cutOf(plan).end_ms;
  plan.segments.forEach((segment, index) => {
    if (segment.kind !== "silence") {
      return;
    }
    const after = plan.segments.slice(index + 1).find((entry) => entry.kind === "audio");
    found.push({ at_source_ms: after?.source_start_ms ?? end, duration_ms: segment.duration_ms });
  });
  return found;
}

/** A plan that plays the listed source ranges one after the other, nothing else. */
export function planOfRanges(
  ranges: readonly { start_ms: number; end_ms: number }[],
  sourceDurationMs: number,
): PlaybackPlan {
  let play = 0;
  const segments: Segment[] = ranges.map((range) => {
    const duration = Math.max(0, range.end_ms - range.start_ms);
    const segment: Segment = {
      kind: "audio",
      source_start_ms: range.start_ms,
      source_end_ms: range.end_ms,
      play_start_ms: play,
      duration_ms: duration,
    };
    play += duration;
    return segment;
  });
  return { source_duration_ms: sourceDurationMs, play_duration_ms: play, segments };
}

export const TRIAL_MS = 4000;

/** The two ranges of a trial: 4 s from the new start, then the 4 s before the new end. */
export function trialRanges(
  startMs: number,
  endMs: number,
): { start_ms: number; end_ms: number }[] {
  if (endMs - startMs <= 2 * TRIAL_MS) {
    return [{ start_ms: startMs, end_ms: endMs }];
  }
  return [
    { start_ms: startMs, end_ms: startMs + TRIAL_MS },
    { start_ms: endMs - TRIAL_MS, end_ms: endMs },
  ];
}
