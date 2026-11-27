import { useEffect, useRef } from "react";
import type { KeyboardEvent, PointerEvent } from "react";
import { useTranslation } from "react-i18next";

import { formatClock } from "./format-time";
import type { Silence } from "./playback";
import type { WaveState } from "./use-peaks";

export const MIN_CUT_MS = 1000;
export const FINE_STEP_MS = 100;
export const STEP_MS = 1000;
export const BIG_STEP_MS = 10_000;

export interface Cut {
  start_ms: number;
  end_ms: number;
}

export interface WaveformProps {
  durationMs: number;
  wave: WaveState;
  cut: Cut;
  silences: readonly Silence[];
  evidence: (Cut & { poor?: boolean }) | null;
  playheadMs: number;
  onSeek: (sourceMs: number) => void;
  onCutChange: (cut: Cut) => void;
}

const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));

/** The allowed range of a handle, so the marks stay at least one second apart. */
export function handleLimits(edge: "start" | "end", cut: Cut, durationMs: number) {
  return edge === "start"
    ? { low: 0, high: Math.max(0, cut.end_ms - MIN_CUT_MS) }
    : { low: Math.min(durationMs, cut.start_ms + MIN_CUT_MS), high: durationMs };
}

function drawWave(canvas: HTMLCanvasElement, wave: WaveState, durationMs: number): void {
  const context = typeof canvas.getContext === "function" ? canvas.getContext("2d") : null;
  if (context === null) {
    return;
  }
  const width = canvas.width;
  const height = canvas.height;
  context.clearRect(0, 0, width, height);
  if (wave.kind !== "ready" || durationMs <= 0) {
    return;
  }
  context.fillStyle = "currentColor";
  const middle = height / 2;
  for (const track of wave.tracks) {
    const from = (track.startMs / durationMs) * width;
    const span = ((track.endMs - track.startMs) / durationMs) * width;
    const bins = track.peaks.max.length;
    for (let x = 0; x < span; x += 1) {
      const bin = Math.min(bins - 1, Math.floor((x / span) * bins));
      const high = track.peaks.max[bin] ?? 0;
      const low = track.peaks.min[bin] ?? 0;
      context.fillRect(from + x, middle - high * middle, 1, Math.max(1, (high - low) * middle));
    }
  }
}

export function Waveform({
  durationMs,
  wave,
  cut,
  silences,
  evidence,
  playheadMs,
  onSeek,
  onCutChange,
}: WaveformProps) {
  const { t } = useTranslation("import-review");
  const track = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const dragging = useRef<"start" | "end" | null>(null);
  const share = (ms: number) => `${String(durationMs > 0 ? (ms / durationMs) * 100 : 0)}%`;

  useEffect(() => {
    if (canvas.current !== null) {
      drawWave(canvas.current, wave, durationMs);
    }
  }, [wave, durationMs]);

  const msAt = (event: PointerEvent): number => {
    const box = track.current?.getBoundingClientRect();
    if (box === undefined || box.width === 0) {
      return 0;
    }
    return clamp(Math.round(((event.clientX - box.left) / box.width) * durationMs), 0, durationMs);
  };

  const move = (edge: "start" | "end", ms: number) => {
    const { low, high } = handleLimits(edge, cut, durationMs);
    const value = clamp(Math.round(ms), low, high);
    onCutChange(edge === "start" ? { ...cut, start_ms: value } : { ...cut, end_ms: value });
  };

  const onKey = (edge: "start" | "end", event: KeyboardEvent) => {
    const current = edge === "start" ? cut.start_ms : cut.end_ms;
    const { low, high } = handleLimits(edge, cut, durationMs);
    const step = event.shiftKey ? FINE_STEP_MS : STEP_MS;
    const moves: Record<string, number> = {
      ArrowLeft: current - step,
      ArrowDown: current - step,
      ArrowRight: current + step,
      ArrowUp: current + step,
      PageDown: current - BIG_STEP_MS,
      PageUp: current + BIG_STEP_MS,
      Home: low,
      End: high,
    };
    const next = moves[event.key];
    if (next === undefined) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    move(edge, next);
  };

  const handle = (edge: "start" | "end") => {
    const value = edge === "start" ? cut.start_ms : cut.end_ms;
    const { low, high } = handleLimits(edge, cut, durationMs);
    return (
      <div
        role="slider"
        tabIndex={0}
        className="review-wave__handle"
        data-edge={edge}
        aria-label={t(edge === "start" ? "wave.cutStart" : "wave.cutEnd")}
        aria-orientation="horizontal"
        aria-valuemin={low}
        aria-valuemax={high}
        aria-valuenow={value}
        aria-valuetext={formatClock(value)}
        style={{ left: share(value) }}
        onKeyDown={(event) => {
          onKey(edge, event);
        }}
        onPointerDown={(event) => {
          event.stopPropagation();
          dragging.current = edge;
          if (typeof event.currentTarget.setPointerCapture === "function") {
            event.currentTarget.setPointerCapture(event.pointerId);
          }
        }}
        onPointerMove={(event) => {
          if (dragging.current === edge) {
            move(edge, msAt(event));
          }
        }}
        onPointerUp={(event) => {
          dragging.current = null;
          if (typeof event.currentTarget.releasePointerCapture === "function") {
            event.currentTarget.releasePointerCapture(event.pointerId);
          }
        }}
      />
    );
  };

  return (
    <div className="review-wave">
      <div
        ref={track}
        className="review-wave__track"
        data-plain={wave.kind === "ready" ? undefined : "true"}
        onPointerDown={(event) => {
          onSeek(msAt(event));
        }}
      >
        <canvas
          ref={canvas}
          className="review-wave__canvas"
          width={1000}
          height={96}
          aria-hidden="true"
        />
        <div className="review-wave__dim" style={{ left: 0, width: share(cut.start_ms) }} />
        <div
          className="review-wave__dim"
          style={{ left: share(cut.end_ms), width: share(durationMs - cut.end_ms) }}
        />
        {evidence === null ? null : (
          <div
            className={
              evidence.poor === true
                ? "review-wave__evidence review-wave__evidence--poor"
                : "review-wave__evidence"
            }
            data-testid="wave-evidence"
            role={evidence.poor === true ? "img" : undefined}
            aria-label={evidence.poor === true ? t("match.wave") : undefined}
            style={{
              left: share(evidence.start_ms),
              width: share(evidence.end_ms - evidence.start_ms),
            }}
          />
        )}
        {evidence !== null && evidence.poor === true ? (
          <span
            className="review-wave__poor-text"
            data-testid="wave-poor-text"
            style={{ left: `min(${share(evidence.start_ms)}, calc(100% - 7.5rem))` }}
          >
            {t("match.wave")}
          </span>
        ) : null}
        {silences.map((silence, index) => (
          <div
            key={`${String(silence.at_source_ms)}-${String(index)}`}
            className="review-wave__silence"
            data-testid="wave-silence"
            title={t("wave.silenceMark", {
              seconds: Math.round(silence.duration_ms / 1000),
              at: formatClock(silence.at_source_ms),
            })}
            style={{ left: share(silence.at_source_ms) }}
          />
        ))}
        <div
          className="review-wave__playhead"
          data-testid="wave-playhead"
          style={{ left: share(playheadMs) }}
        />
        {handle("start")}
        {handle("end")}
      </div>
      {wave.kind === "too_long" ? <p className="review-wave__note">{t("wave.tooLong")}</p> : null}
      {wave.kind === "unavailable" ? (
        <p className="review-wave__note">{t("wave.unavailable")}</p>
      ) : null}
    </div>
  );
}
