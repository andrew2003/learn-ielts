import { useEffect, useId } from "react";
import { useTranslation } from "react-i18next";

import { formatClock } from "./clock";
import type { ClockBase } from "./clock";
import { useClock } from "./useClock";

export interface ClockProps {
  base: ClockBase | null;
  running: boolean;
  onMark: (seconds: number) => void;
}

export function Clock({ base, running, onMark }: ClockProps) {
  const { t } = useTranslation("room");
  const labelId = useId();
  const reading = useClock(base, running);
  const announce = reading.announce;
  useEffect(() => {
    if (announce !== null) {
      onMark(announce.seconds);
    }
    // The mark is announced once per crossing, not once per render.
  }, [announce?.id]);
  const left = reading.remainingMs;
  return (
    <div className="room-clock">
      <span id={labelId} className="room-clock__label">
        {t("clock.label")}
      </span>
      <span role="timer" aria-labelledby={labelId} className="room-clock__value">
        {left === null ? "–" : left === 0 ? t("clock.timeUp") : formatClock(left)}
      </span>
      {left === null ? <span className="room-clock__none">{t("clock.none")}</span> : null}
    </div>
  );
}
