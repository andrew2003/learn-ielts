import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

const SECOND = 1000;
const MINUTE = 60 * SECOND;

/** When the step was first opened, kept so that a visit to another screen does not reset it. */
function startOf(key: string): number {
  try {
    const held = Number(sessionStorage.getItem(key));
    if (held > 0) {
      return held;
    }
    const now = Date.now();
    sessionStorage.setItem(key, String(now));
    return now;
  } catch {
    return Date.now();
  }
}

/** A soft clock: going over the planned time only says so. */
export function StepClock({ id, minutes }: { id: string; minutes: number }) {
  const { t } = useTranslation("guided");
  const [start] = useState(() => startOf(`learn-ielts.guided-clock.${id}`));
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => {
      setNow(Date.now());
    }, SECOND);
    return () => {
      clearInterval(timer);
    };
  }, []);
  const passed = Math.max(0, now - start);
  const elapsed = `${String(Math.floor(passed / MINUTE))}:${String(
    Math.floor((passed % MINUTE) / SECOND),
  ).padStart(2, "0")}`;
  return (
    <>
      <p className="guided-muted">{t("clock.time", { elapsed, minutes })}</p>
      <p role="status">{passed > minutes * MINUTE ? t("clock.over") : ""}</p>
    </>
  );
}
