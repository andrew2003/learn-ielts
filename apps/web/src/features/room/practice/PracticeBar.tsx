import { Button, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import { formatClock } from "../clock";
import type { PracticeAudio, RoomAudio } from "../audio/useRoomAudio";

export const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2] as const;
export const SKIP_MS = 3000;

export interface PracticeBarProps {
  audio: PracticeAudio;
  playing: boolean;
  disabled: boolean;
  onHide: () => void;
  /** The loading state of the audio; the bar says why it is greyed out. */
  loading: RoomAudio;
  online: boolean;
}

/** Why the bar cannot play yet: offline, unsupported, a failed part or a part still loading. */
function AudioStatus({ audio, online }: { audio: RoomAudio; online: boolean }) {
  const { t } = useTranslation("room");
  if (audio.unsupported) {
    return (
      <Notice kind="error">
        <span role="alert">{t("audio.unsupported")}</span>
      </Notice>
    );
  }
  const failed = Object.entries(audio.parts).find(([, load]) => load.status === "failed");
  if (failed !== undefined) {
    const [part, load] = failed;
    const code = load.status === "failed" ? load.code : "AUDIO_NETWORK";
    return (
      <div className="practice-bar__status">
        <Notice kind="error">
          <span role="alert">
            {t(`audio.error.${code}`, { defaultValue: t("audio.error.AUDIO_NETWORK") })}
          </span>
        </Notice>
        <Button
          variant="secondary"
          onClick={() => {
            audio.retry(Number(part));
          }}
        >
          {t("soundCheck.retry")}
        </Button>
      </div>
    );
  }
  if (!online) {
    return (
      <p className="practice-bar__hint" role="status">
        {t("start.offline")}
      </p>
    );
  }
  if (audio.firstMissing !== null) {
    return (
      <p className="practice-bar__hint" role="status">
        {t("start.loading", {
          part: audio.firstMissing.part,
          percent: audio.firstMissing.percent,
        })}
      </p>
    );
  }
  return null;
}

const stamp = (ms: number | null): string => (ms === null ? "–" : formatClock(ms));

/** The listening tools of the Practice room. */
export function PracticeBar({
  audio,
  playing,
  disabled,
  onHide,
  loading,
  online,
}: PracticeBarProps) {
  const { t } = useTranslation("room");
  const { loop } = audio;
  return (
    <div className="practice-bar">
      <AudioStatus audio={loading} online={online} />
      <div className="practice-bar__tools" role="toolbar" aria-label={t("practice.bar.label")}>
        <Button
          disabled={disabled}
          onClick={() => {
            void audio.toggle();
          }}
        >
          {playing ? t("practice.bar.pause") : t("practice.bar.play")}
        </Button>
        <Button
          variant="secondary"
          disabled={disabled}
          onClick={() => {
            void audio.seekBy(-SKIP_MS);
          }}
        >
          {t("practice.bar.back")}
        </Button>
        <Button
          variant="secondary"
          disabled={disabled}
          onClick={() => {
            void audio.seekBy(SKIP_MS);
          }}
        >
          {t("practice.bar.forward")}
        </Button>
        <Button variant="secondary" disabled={disabled} onClick={audio.markA}>
          {t("practice.bar.setA")}
        </Button>
        <Button variant="secondary" disabled={disabled} onClick={audio.markB}>
          {t("practice.bar.setB")}
        </Button>
        <Button
          variant="secondary"
          disabled={disabled || (loop.a === null && loop.b === null)}
          onClick={audio.clearLoop}
        >
          {t("practice.bar.clearLoop")}
        </Button>
        <span className="practice-bar__loop">
          {t("practice.bar.loop", { a: stamp(loop.a), b: stamp(loop.b) })}
        </span>
        <label className="practice-bar__speed">
          {t("practice.bar.speed")}
          <select
            value={audio.rate}
            disabled={disabled}
            onChange={(event) => {
              void audio.setRate(Number(event.target.value));
            }}
          >
            {SPEEDS.map((speed) => (
              <option key={speed} value={speed}>
                {t("practice.bar.speedValue", { value: speed })}
              </option>
            ))}
          </select>
        </label>
        <Button variant="secondary" onClick={onHide}>
          {t("practice.bar.hide")}
        </Button>
      </div>
    </div>
  );
}
