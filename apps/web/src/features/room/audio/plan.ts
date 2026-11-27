import type { AttemptAudio } from "./types";

export interface PlanSegment {
  kind: "audio" | "silence";
  source_start_ms: number;
  source_end_ms: number;
  /** Where the segment starts on the play timeline of its part. */
  play_start_ms: number;
  duration_ms: number;
}

export interface PartPlan {
  index: number;
  part: number;
  mediaId: string;
  sha256: string;
  /** Start and end on the timeline of the whole exam. */
  startMs: number;
  endMs: number;
  durationMs: number;
  segments: PlanSegment[];
}

export interface Timeline {
  parts: PartPlan[];
  totalMs: number;
}

function isSegment(value: unknown): value is PlanSegment {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const item = value as Record<string, unknown>;
  return (
    (item["kind"] === "audio" || item["kind"] === "silence") &&
    typeof item["source_start_ms"] === "number" &&
    typeof item["source_end_ms"] === "number" &&
    typeof item["play_start_ms"] === "number" &&
    typeof item["duration_ms"] === "number"
  );
}

/** The optional `segments` of an entry, read in one place until the generated client has them. */
export function readSegments(entry: AttemptAudio): PlanSegment[] | null {
  const raw = (entry as { segments?: unknown }).segments;
  if (!Array.isArray(raw) || raw.length === 0 || !raw.every(isSegment)) {
    return null;
  }
  return [...raw].sort((a, b) => a.play_start_ms - b.play_start_ms);
}

export function buildTimeline(audio: readonly AttemptAudio[]): Timeline {
  const ordered = [...audio].sort((a, b) => a.part - b.part);
  let cursor = 0;
  const parts = ordered.map((entry, index): PartPlan => {
    const segments = readSegments(entry) ?? [
      {
        kind: "audio",
        source_start_ms: 0,
        source_end_ms: entry.duration_ms,
        play_start_ms: 0,
        duration_ms: entry.duration_ms,
      },
    ];
    const plan: PartPlan = {
      index,
      part: entry.part,
      mediaId: entry.media_id,
      sha256: entry.sha256,
      startMs: cursor,
      endMs: cursor + entry.duration_ms,
      durationMs: entry.duration_ms,
      segments,
    };
    cursor += entry.duration_ms;
    return plan;
  });
  return { parts, totalMs: cursor };
}

/** Index of the part that plays at a position of the exam timeline. */
export function partIndexAt(timeline: Timeline, positionMs: number): number {
  const last = timeline.parts.length - 1;
  for (const part of timeline.parts) {
    if (positionMs < part.endMs) {
      return part.index;
    }
  }
  return Math.max(last, 0);
}
