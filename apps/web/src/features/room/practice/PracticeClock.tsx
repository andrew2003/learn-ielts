import { useId } from "react";
import { useTranslation } from "react-i18next";

import { formatClock } from "../clock";
import type { ClockBase } from "../clock";
import { useClock } from "../useClock";

/** The soft timer: it only reminds; it never closes or submits. */
export function PracticeClock({ base }: { base: ClockBase | null }) {
  const { t } = useTranslation("room");
  const labelId = useId();
  const reading = useClock(base, base !== null);
  const left = reading.remainingMs;
  return (
    <div className="room-clock room-clock--soft">
      <span id={labelId} className="room-clock__label">
        {t("practice.timer.label")}
      </span>
      <span role="timer" aria-labelledby={labelId} className="room-clock__value">
        {left === null ? "–" : left === 0 ? t("practice.timer.up") : formatClock(left)}
      </span>
    </div>
  );
}
