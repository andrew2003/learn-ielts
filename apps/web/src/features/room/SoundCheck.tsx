import { Button, Notice, ProgressBar } from "@learn-ielts/ui";
import { useId, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { RoomAudio } from "./audio/useRoomAudio";

export function VolumeControl({ audio }: { audio: RoomAudio }) {
  const { t } = useTranslation("room");
  const id = useId();
  return (
    <div className="room-volume">
      <label htmlFor={id}>{t("soundCheck.volume")}</label>
      <input
        id={id}
        type="range"
        min={0.05}
        max={1}
        step={0.05}
        value={audio.volume}
        onChange={(event) => {
          audio.setVolume(Number(event.target.value));
        }}
      />
    </div>
  );
}

function PartRow({ audio, part }: { audio: RoomAudio; part: number }) {
  const { t } = useTranslation("room");
  const load = audio.parts[part];
  const label = t("soundCheck.part", { part });
  return (
    <li className="room-parts__row">
      <span className="room-parts__name">{label}</span>
      {load?.status === "failed" ? (
        <div className="room-parts__failed">
          <Notice kind="error">
            <span role="alert">
              {t(`audio.error.${load.code}`, { defaultValue: t("audio.error.AUDIO_NETWORK") })}
            </span>
          </Notice>
          <Button
            variant="secondary"
            onClick={() => {
              audio.retry(part);
            }}
            aria-label={`${t("soundCheck.retry")}: ${label}`}
          >
            {t("soundCheck.retry")}
          </Button>
        </div>
      ) : load?.status === "ready" ? (
        <span className="room-parts__state">{t("soundCheck.ready")}</span>
      ) : (
        <>
          <ProgressBar
            label={label}
            value={load?.status === "loading" ? load.percent : 0}
            max={100}
          />
          <span className="room-parts__state">
            {load?.status === "loading"
              ? t("soundCheck.percent", { percent: load.percent })
              : t("soundCheck.waiting")}
          </span>
        </>
      )}
    </li>
  );
}

export interface StartControlProps {
  audio: RoomAudio;
  online: boolean;
  /** The sound must be confirmed before a first start; not before a continue. */
  needsSound: boolean;
  label: string;
  onPress: () => void;
}

/** The Start or Continue button. While something is missing it is `aria-disabled` and says why. */
export function StartControl({ audio, online, needsSound, label, onPress }: StartControlProps) {
  const { t } = useTranslation("room");
  const reasonId = useId();
  const reason = useRef<HTMLParagraphElement>(null);
  const failed = Object.entries(audio.parts).find(([, load]) => load.status === "failed");
  let why: string | null = null;
  if (!online) {
    why = t("start.offline");
  } else if (failed !== undefined) {
    why = t("start.failedPart", { part: failed[0] });
  } else if (audio.firstMissing !== null) {
    why = t("start.loading", {
      part: audio.firstMissing.part,
      percent: audio.firstMissing.percent,
    });
  } else if (needsSound && !audio.soundConfirmed) {
    why = t("start.confirmFirst");
  } else if (audio.timeline.parts.length === 0) {
    why = t("start.loading", { part: 1, percent: 0 });
  }
  const blocked = why !== null || audio.starting;
  return (
    <div className="room-start">
      <Button
        aria-disabled={blocked ? true : undefined}
        aria-describedby={why === null ? undefined : reasonId}
        loading={audio.starting}
        onClick={() => {
          if (why !== null) {
            reason.current?.focus();
            return;
          }
          onPress();
        }}
      >
        {audio.starting ? t("start.starting") : label}
      </Button>
      {why === null ? null : (
        <p id={reasonId} ref={reason} tabIndex={-1} className="room-start__reason">
          {why}
        </p>
      )}
    </div>
  );
}

export function SoundCheck({
  audio,
  online,
  onStart,
}: {
  audio: RoomAudio;
  online: boolean;
  onStart: () => void;
}) {
  const { t } = useTranslation("room");
  return (
    <section className="room-sound" aria-labelledby="room-sound-title">
      <h2 id="room-sound-title">{t("soundCheck.title")}</h2>
      <p>{t("soundCheck.intro")}</p>
      {audio.unsupported ? (
        <Notice kind="error">
          <span role="alert">{t("audio.unsupported")}</span>
        </Notice>
      ) : null}
      <div className="room-sound__tools">
        <Button variant="secondary" onClick={audio.playTestSound}>
          {t("soundCheck.test")}
        </Button>
        <VolumeControl audio={audio} />
        <Button
          variant="secondary"
          aria-pressed={audio.soundConfirmed}
          onClick={audio.confirmSound}
        >
          {audio.soundConfirmed ? t("soundCheck.confirmed") : t("soundCheck.confirm")}
        </Button>
      </div>
      <h3>{t("soundCheck.parts")}</h3>
      <ul className="room-parts">
        {audio.timeline.parts.map((plan) => (
          <PartRow key={plan.part} audio={audio} part={plan.part} />
        ))}
      </ul>
      {audio.startFailed ? (
        <Notice kind="error">
          <span role="alert">{t("start.refused")}</span>
        </Notice>
      ) : null}
      <StartControl
        audio={audio}
        online={online}
        needsSound
        label={t("start.button")}
        onPress={onStart}
      />
    </section>
  );
}
