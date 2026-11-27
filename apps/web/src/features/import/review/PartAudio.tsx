import { Button, Notice, SegmentedControl, TextField } from "@learn-ielts/ui";
import { useEffect, useState, useSyncExternalStore } from "react";
import type { KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import type { PlaybackPlan } from "../../../api/content";
import { formatClock } from "./format-time";
import type { NewOp } from "./edit-queue";
import { SPEEDS } from "./part-player";
import type { PartPlayer, PartSource } from "./part-player";
import { cutOf, planOfRanges, silencesOf, sourceToPlay, trialRanges } from "./playback";
import { usePeaks } from "./use-peaks";
import { Waveform } from "./Waveform";
import type { Cut } from "./Waveform";

export const MIN_SILENCE_S = 1;
export const MAX_SILENCE_S = 600;
export const SKIP_MS = 5000;

export interface Hint {
  at_ms: number;
  duration_ms: number;
}

export interface PartAudioProps {
  part: number;
  plan: PlaybackPlan;
  sources: PartSource[];
  urls: ReadonlyMap<string, string>;
  player: PartPlayer;
  evidence: { text: string; start_ms: number; end_ms: number; poor: boolean } | null;
  hint: Hint | null;
  enqueue: (op: NewOp) => void;
  errorText: string | null;
  linksFailed: boolean;
  onRetryLinks: () => void;
}

function sameCut(a: Cut, b: Cut): boolean {
  return a.start_ms === b.start_ms && a.end_ms === b.end_ms;
}

export function PartAudio({
  part,
  plan,
  sources,
  urls,
  player,
  evidence,
  hint,
  enqueue,
  errorText,
  linksFailed,
  onRetryLinks,
}: PartAudioProps) {
  const { t } = useTranslation("import-review");
  const snap = useSyncExternalStore(player.subscribe, player.getSnapshot);
  const saved = cutOf(plan);
  const [pending, setPending] = useState<Cut>(saved);
  const [seconds, setSeconds] = useState("3");
  const [at, setAt] = useState<string | null>(null);
  const [problem, setProblem] = useState<"seconds" | "at" | null>(null);

  useEffect(() => {
    setPending({ start_ms: saved.start_ms, end_ms: saved.end_ms });
  }, [saved.start_ms, saved.end_ms]);

  let offset = 0;
  const files = sources.map((source) => {
    const startMs = offset;
    offset += source.durationMs ?? 0;
    return { fileId: source.fileId, startMs, endMs: offset, url: urls.get(source.fileId) };
  });
  const wave = usePeaks(files);
  const durationMs = plan.source_duration_ms;
  const silences = silencesOf(plan);
  const changed = !sameCut(pending, saved);
  const playheadSource = snap.sourceMs;
  const trialRunning = snap.mode === "trial";
  const evidenceRunning = snap.mode === "evidence";

  const toggle = () => {
    if (snap.playing) {
      if (snap.mode === "main") {
        player.pause();
      } else {
        player.stop();
      }
    } else {
      player.play();
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === " " && event.target === event.currentTarget) {
      event.preventDefault();
      toggle();
    }
  };

  const addSilence = () => {
    const length = Number(seconds);
    if (!Number.isInteger(length) || length < MIN_SILENCE_S || length > MAX_SILENCE_S) {
      setProblem("seconds");
      return;
    }
    const position = at === null ? playheadSource : Math.round(Number(at) * 1000);
    if (!Number.isFinite(position) || position < 0 || position > durationMs) {
      setProblem("at");
      return;
    }
    setProblem(null);
    enqueue({ op: "insert_silence", part, at_ms: position, duration_ms: length * 1000 });
    setAt(null);
  };

  const playEvidence = () => {
    if (evidence === null) {
      return;
    }
    player.playTemp(
      planOfRanges([{ start_ms: evidence.start_ms, end_ms: evidence.end_ms }], durationMs),
      "evidence",
      evidence.end_ms,
    );
  };

  const seekSource = (ms: number) => {
    const play = sourceToPlay(plan, ms);
    if (play !== null) {
      player.seek(play);
    }
  };

  const op = (value: NewOp) => {
    enqueue(value);
  };

  return (
    <div
      className="review-audio__part"
      role="group"
      tabIndex={0}
      aria-label={t("panel.part", { part })}
      onKeyDown={onKeyDown}
    >
      {linksFailed ? (
        <Notice kind="error">
          <p role="alert">{t("panel.linksFailed")}</p>
          <Button variant="secondary" onClick={onRetryLinks}>
            {t("panel.retryLinks")}
          </Button>
        </Notice>
      ) : null}
      {errorText === null ? null : (
        <p className="review-audio__error" role="alert">
          {errorText}
        </p>
      )}
      {hint === null ? null : (
        <Notice kind="info">
          <p>{t("hint.noReadingTime", { seconds: Math.round(hint.duration_ms / 1000) })}</p>
          <div className="review-audio__row">
            <Button
              variant="secondary"
              onClick={() => {
                op({
                  op: "insert_silence",
                  part,
                  at_ms: hint.at_ms,
                  duration_ms: hint.duration_ms,
                });
              }}
            >
              {t("hint.add")}
            </Button>
            <Button
              variant="secondary"
              onClick={() => {
                op({ op: "dismiss_hint", part, code: "NO_READING_TIME" });
              }}
            >
              {t("hint.notNow")}
            </Button>
          </div>
        </Notice>
      )}
      <div className="review-audio__row">
        <Button onClick={toggle}>{snap.playing ? t("panel.pause") : t("panel.play")}</Button>
        <Button
          variant="secondary"
          onClick={() => {
            player.seek(snap.playMs - SKIP_MS);
          }}
        >
          {t("panel.back")}
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            player.seek(snap.playMs + SKIP_MS);
          }}
        >
          {t("panel.forward")}
        </Button>
        <span className="review-audio__time" data-testid="audio-time">
          {t("panel.time", {
            now: formatClock(snap.playMs),
            total: formatClock(plan.play_duration_ms),
          })}
        </span>
      </div>
      <SegmentedControl<string>
        label={t("panel.speed")}
        value={String(snap.rate)}
        options={SPEEDS.map((speed) => ({
          value: String(speed),
          label: t("panel.speedOption", { value: speed }),
        }))}
        onChange={(value) => {
          player.setRate(Number(value));
        }}
      />
      <Waveform
        durationMs={durationMs}
        wave={wave}
        cut={pending}
        silences={silences}
        evidence={evidence}
        playheadMs={playheadSource}
        onSeek={seekSource}
        onCutChange={setPending}
      />
      <div className="review-audio__row">
        {trialRunning ? (
          <Button
            variant="secondary"
            onClick={() => {
              player.stop();
            }}
          >
            {t("panel.stopTrial")}
          </Button>
        ) : (
          <Button
            variant="secondary"
            onClick={() => {
              player.playTemp(
                planOfRanges(trialRanges(pending.start_ms, pending.end_ms), durationMs),
                "trial",
                null,
              );
            }}
          >
            {t("panel.tryCut")}
          </Button>
        )}
        <Button
          disabled={!changed}
          onClick={() => {
            op({ op: "set_audio_cut", part, start_ms: pending.start_ms, end_ms: pending.end_ms });
          }}
        >
          {t("panel.applyCut")}
        </Button>
        <Button
          variant="secondary"
          disabled={!changed}
          onClick={() => {
            setPending({ start_ms: saved.start_ms, end_ms: saved.end_ms });
          }}
        >
          {t("panel.resetMarks")}
        </Button>
      </div>
      <ul className="review-audio__facts">
        <li>
          {t("panel.cutFact", { from: formatClock(saved.start_ms), to: formatClock(saved.end_ms) })}
        </li>
        <li>
          {silences.length === 0
            ? t("panel.silencesNone")
            : t("panel.silencesFact", {
                list: silences
                  .map((silence) =>
                    t("panel.silenceItem", {
                      seconds: Math.round(silence.duration_ms / 1000),
                      at: formatClock(silence.at_source_ms),
                    }),
                  )
                  .join(", "),
              })}
        </li>
      </ul>
      {evidence === null ? null : (
        <div className="review-audio__evidence">
          <p>{t("panel.evidence", { text: evidence.text })}</p>
          <Button
            variant="secondary"
            onClick={
              evidenceRunning
                ? () => {
                    player.stop();
                  }
                : playEvidence
            }
          >
            {evidenceRunning ? t("panel.stopEvidence") : t("panel.playEvidence")}
          </Button>
        </div>
      )}
      <form
        className="review-audio__silence"
        aria-label={t("panel.silenceForm")}
        onSubmit={(event) => {
          event.preventDefault();
          addSilence();
        }}
      >
        <TextField
          type="number"
          label={t("panel.silenceSeconds")}
          value={seconds}
          onChange={(event) => {
            setSeconds(event.target.value);
          }}
          {...(problem === "seconds"
            ? { error: t("panel.silenceProblem", { min: MIN_SILENCE_S, max: MAX_SILENCE_S }) }
            : {})}
        />
        <TextField
          type="number"
          step="0.1"
          label={t("panel.silenceAt")}
          value={at ?? String(Math.round(playheadSource) / 1000)}
          onChange={(event) => {
            setAt(event.target.value);
          }}
          {...(problem === "at" ? { error: t("panel.silenceAtProblem") } : {})}
        />
        <Button type="submit" variant="secondary">
          {t("panel.addSilence")}
        </Button>
      </form>
    </div>
  );
}
