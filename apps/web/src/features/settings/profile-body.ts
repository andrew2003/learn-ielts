import type { BandSetInput, Profile, ProfileInput } from "../../api/profile";

/** The fields of the profile the learner can touch; each is replaced as a whole. */
export type ProfileField =
  | "current_band"
  | "target_band"
  | "exam_date"
  | "weakest_skill"
  | "minutes_per_day"
  | "days_per_week";

export type Touched = Partial<{
  current_band: number | null;
  target_band: number | null;
  exam_date: string | null;
  weakest_skill: Profile["weakest_skill"];
  minutes_per_day: number;
  days_per_week: number;
  onboarding_done: true;
}>;

/** A target this far above the current band gets a plain notice. One place to change it. */
export const FAR_TARGET_GAP = 2.0;

function bandOf(overall: number | null): BandSetInput | undefined {
  return overall === null ? undefined : { overall };
}

function keptBand(profile: Profile, key: "current_band" | "target_band"): BandSetInput | undefined {
  const band = profile[key];
  const entries = Object.entries(band).filter(([, value]) => value !== null);
  return entries.length === 0 ? undefined : Object.fromEntries(entries);
}

/**
 * What the PUT carries: every value the learner chose so far and, of the fields named in
 * `defaults_used`, only the ones touched now, so an untouched default stays a default.
 */
export function profileBody(profile: Profile, touched: Touched): ProfileInput {
  const body: ProfileInput = {};
  const chosen = (field: ProfileField) => !profile.defaults_used.includes(field);
  const current = keptBand(profile, "current_band");
  const target = keptBand(profile, "target_band");
  if (current !== undefined && chosen("current_band")) {
    body.current_band = current;
  }
  if (target !== undefined && chosen("target_band")) {
    body.target_band = target;
  }
  if (profile.exam_date !== null && chosen("exam_date")) {
    body.exam_date = profile.exam_date;
  }
  if (profile.weakest_skill !== null && chosen("weakest_skill")) {
    body.weakest_skill = profile.weakest_skill;
  }
  if (chosen("minutes_per_day")) {
    body.minutes_per_day = profile.minutes_per_day;
  }
  if (chosen("days_per_week")) {
    body.days_per_week = profile.days_per_week;
  }
  if (profile.onboarding_done) {
    body.onboarding_done = true;
  }

  if ("current_band" in touched) {
    const next = bandOf(touched.current_band ?? null);
    if (next === undefined) {
      delete body.current_band;
    } else {
      body.current_band = { ...body.current_band, ...next };
    }
  }
  if ("target_band" in touched) {
    const next = bandOf(touched.target_band ?? null);
    if (next === undefined) {
      delete body.target_band;
    } else {
      body.target_band = { ...body.target_band, ...next };
    }
  }
  if ("exam_date" in touched) {
    if (touched.exam_date == null) {
      delete body.exam_date;
    } else {
      body.exam_date = touched.exam_date;
    }
  }
  if ("weakest_skill" in touched) {
    if (touched.weakest_skill == null) {
      delete body.weakest_skill;
    } else {
      body.weakest_skill = touched.weakest_skill;
    }
  }
  if (touched.minutes_per_day !== undefined) {
    body.minutes_per_day = touched.minutes_per_day;
  }
  if (touched.days_per_week !== undefined) {
    body.days_per_week = touched.days_per_week;
  }
  if (touched.onboarding_done === true) {
    body.onboarding_done = true;
  }
  return body;
}
