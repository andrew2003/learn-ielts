/** A study day is the calendar day at UTC+07:00, written `YYYY-MM-DD`. */
export type StudyDay = string;

const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;
const STUDY_OFFSET_MS = 7 * HOUR_MS;
const NOON_MS = 12 * HOUR_MS;
/** A run that starts closer than this to local midnight would see the day change under it. */
const MARGIN_MS = 5 * 60_000;

const startOf = (day: StudyDay): number => Date.parse(`${day}T00:00:00.000Z`) - STUDY_OFFSET_MS;

export function studyDay(at: Date): StudyDay {
  return new Date(at.getTime() + STUDY_OFFSET_MS).toISOString().slice(0, 10);
}

export function addDays(day: StudyDay, days: number): StudyDay {
  return new Date(Date.parse(`${day}T00:00:00.000Z`) + days * DAY_MS).toISOString().slice(0, 10);
}

/** 12:00 local time of the day. */
export function noonOf(day: StudyDay): string {
  return new Date(startOf(day) + NOON_MS).toISOString();
}

/** A card due on a day is due from the local midnight that starts it. */
export function dueOn(day: StudyDay): string {
  return new Date(startOf(day)).toISOString();
}

/** 0, or how long to wait so that the next study day has started. */
export function msUntilSafeStart(now: Date): number {
  const left = startOf(addDays(studyDay(now), 1)) - now.getTime();
  return left < MARGIN_MS ? left + 1000 : 0;
}
