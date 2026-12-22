import { Button, SegmentedControl, SelectField, TextField } from "@learn-ielts/ui";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import type { Profile } from "../../api/profile";
import { useSession } from "../../api/session";
import { useSettings } from "../../app/settings";
import { LANGUAGES, LANGUAGE_CODES } from "../../i18n/setup";
import { usePlacement } from "../grammar/PlacementPage";
import { LevelStrip } from "../listening/level/LevelStrip";
import { planBody, useSaveKeptStudyPlan } from "../plan/use-plan";
import { FAR_TARGET_GAP } from "../settings/profile-body";
import type { Touched } from "../settings/profile-body";
import { useSaveSettings, useSettingValues } from "../settings/queries";
import { TimeZoneLine } from "../settings/TimeZoneLine";
import { useSaveProfile } from "../settings/use-save-profile";

export interface StepApi {
  profile: Profile;
  busy: boolean;
  /** The step says what Next saves; it answers false to stay on the step. */
  register: (save: () => Promise<boolean>) => void;
}

const BANDS = Array.from({ length: 19 }, (_, index) => index * 0.5);
const SKILLS = ["listening", "reading", "writing", "speaking"] as const;
const PRESETS = [10, 15, 20, 30, 45, 60];
const MIN_MINUTES = 5;
const MAX_MINUTES = 240;

const today = (): string => {
  const now = new Date();
  const two = (value: number): string => String(value).padStart(2, "0");
  return `${String(now.getFullYear())}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
};
const bandText = (value: number | null): string => (value === null ? "" : String(value));

export function StepAccount({ register }: StepApi) {
  const { t } = useTranslation("onboarding");
  const me = useSession().data ?? null;
  const { language, setLanguage } = useSettings();
  useEffect(() => {
    register(() => Promise.resolve(true));
  });
  return (
    <div className="onboarding-stack">
      <p>{t("steps.1.lead")}</p>
      {me === null ? null : <p>{t("steps.1.email", { email: me.email })}</p>}
      <TimeZoneLine />
      <SegmentedControl
        name="onboarding-language"
        label={t("steps.1.language")}
        value={language}
        onChange={(next) => {
          setLanguage(next);
        }}
        options={LANGUAGES.map((code) => ({ value: code, label: LANGUAGE_CODES[code] }))}
      />
    </div>
  );
}

function BandSelect({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (next: string) => void;
}) {
  const { t } = useTranslation("onboarding");
  return (
    <SelectField
      label={label}
      value={value}
      onChange={(event) => {
        onChange(event.target.value);
      }}
    >
      <option value="">{t("notSure")}</option>
      {BANDS.map((band) => (
        <option key={band} value={String(band)}>
          {band.toFixed(1)}
        </option>
      ))}
    </SelectField>
  );
}

export function StepBands({ profile, register }: StepApi) {
  const { t } = useTranslation("onboarding");
  const save = useSaveProfile();
  const [current, setCurrent] = useState(bandText(profile.current_band.overall));
  const [target, setTarget] = useState(bandText(profile.target_band.overall));
  const [exam, setExam] = useState(profile.exam_date ?? "");
  const [changed, setChanged] = useState<Set<string>>(new Set());
  const [dateError, setDateError] = useState(false);
  const touch = (field: string) => {
    setChanged((old) => new Set(old).add(field));
  };
  const far = current !== "" && target !== "" && Number(target) - Number(current) > FAR_TARGET_GAP;

  useEffect(() => {
    register(async () => {
      if (exam !== "" && changed.has("exam") && exam < today()) {
        setDateError(true);
        return false;
      }
      setDateError(false);
      const touched: Touched = {};
      if (changed.has("current")) {
        touched.current_band = current === "" ? null : Number(current);
      }
      if (changed.has("target")) {
        touched.target_band = target === "" ? null : Number(target);
      }
      if (changed.has("exam")) {
        touched.exam_date = exam === "" ? null : exam;
      }
      if (Object.keys(touched).length > 0) {
        await save(touched);
      }
      return true;
    });
  });

  return (
    <div className="onboarding-stack">
      <p>{t("steps.2.lead")}</p>
      <BandSelect
        label={t("steps.2.current")}
        value={current}
        onChange={(next) => {
          setCurrent(next);
          touch("current");
        }}
      />
      <BandSelect
        label={t("steps.2.target")}
        value={target}
        onChange={(next) => {
          setTarget(next);
          touch("target");
        }}
      />
      {far ? <p role="status">{t("steps.2.far")}</p> : null}
      <TextField
        type="date"
        label={t("steps.2.exam")}
        value={exam}
        error={dateError ? t("steps.2.pastDate") : undefined}
        onChange={(event) => {
          setExam(event.target.value);
          setDateError(false);
          touch("exam");
        }}
      />
    </div>
  );
}

export function StepWeakSkill({ profile, register }: StepApi) {
  const { t } = useTranslation("onboarding");
  const api = useApi();
  const save = useSaveProfile();
  const savePlan = useSaveKeptStudyPlan();
  const [skill, setSkill] = useState<Profile["weakest_skill"]>(profile.weakest_skill);
  const [minutes, setMinutes] = useState(String(profile.minutes_per_day));
  const [days, setDays] = useState(String(profile.days_per_week));
  const [changed, setChanged] = useState<Set<string>>(new Set());
  const [minutesError, setMinutesError] = useState(false);
  const touch = (field: string) => {
    setChanged((old) => new Set(old).add(field));
  };
  const minutesIsDefault =
    profile.defaults_used.includes("minutes_per_day") && !changed.has("minutes");
  const daysIsDefault = profile.defaults_used.includes("days_per_week") && !changed.has("days");

  useEffect(() => {
    register(async () => {
      const value = Number(minutes);
      if (
        changed.has("minutes") &&
        (!Number.isInteger(value) || value < MIN_MINUTES || value > MAX_MINUTES)
      ) {
        setMinutesError(true);
        return false;
      }
      setMinutesError(false);
      const touched: Touched = {};
      if (changed.has("skill")) {
        touched.weakest_skill = skill;
      }
      if (changed.has("minutes")) {
        touched.minutes_per_day = value;
      }
      if (changed.has("days")) {
        touched.days_per_week = Number(days);
      }
      if (Object.keys(touched).length === 0) {
        return true;
      }
      const stored = await save(touched);
      if (changed.has("minutes") || changed.has("days")) {
        // A saved plan wins over the profile, so it has to take the new values too.
        const plan = await api.getStudyPlan().catch(() => null);
        if (plan?.source === "user") {
          // Leaving the step never depends on this; the last screen shows the plan as it is held.
          await savePlan(
            planBody(
              changed.has("days") ? Number(days) : plan.sessions_per_week,
              changed.has("minutes") ? value : plan.minutes,
              plan.target_date,
              stored.exam_date,
            ),
          ).catch(() => undefined);
        }
      }
      return true;
    });
  });

  return (
    <div className="onboarding-stack">
      <fieldset className="onboarding-cards">
        <legend>{t("steps.3.skill")}</legend>
        {[...SKILLS, null].map((option) => (
          <label key={option ?? "none"} className="onboarding-card">
            <input
              type="radio"
              name="weakest-skill"
              checked={skill === option}
              onChange={() => {
                setSkill(option);
                touch("skill");
              }}
            />
            {option === null ? t("notSure") : t(`skills.${option}`)}
          </label>
        ))}
      </fieldset>
      <TextField
        type="number"
        inputMode="numeric"
        min={MIN_MINUTES}
        max={MAX_MINUTES}
        label={t("steps.3.minutes")}
        hint={minutesIsDefault ? t("default") : undefined}
        value={minutes}
        error={
          minutesError
            ? t("steps.3.minutesError", { min: MIN_MINUTES, max: MAX_MINUTES })
            : undefined
        }
        onChange={(event) => {
          setMinutes(event.target.value);
          setMinutesError(false);
          touch("minutes");
        }}
      />
      <div className="onboarding-row">
        {PRESETS.map((preset) => (
          <Button
            key={preset}
            variant="secondary"
            aria-pressed={minutes === String(preset)}
            onClick={() => {
              setMinutes(String(preset));
              setMinutesError(false);
              touch("minutes");
            }}
          >
            {preset}
          </Button>
        ))}
      </div>
      <SelectField
        label={t("steps.3.days")}
        hint={daysIsDefault ? t("default") : undefined}
        value={days}
        onChange={(event) => {
          setDays(event.target.value);
          touch("days");
        }}
      >
        {[1, 2, 3, 4, 5, 6, 7].map((day) => (
          <option key={day} value={day}>
            {day}
          </option>
        ))}
      </SelectField>
    </div>
  );
}

export function StepLanguage({ register }: StepApi) {
  const { t } = useTranslation("onboarding");
  const values = useSettingValues();
  const save = useSaveSettings();
  const [explain, setExplain] = useState<"vi" | "en" | "both" | null>(null);
  const [reminder, setReminder] = useState<string | null | undefined>(undefined);

  useEffect(() => {
    register(async () => {
      const patch: { explain_lang?: "vi" | "en" | "both"; reminder_time?: string | null } = {};
      if (explain !== null) {
        patch.explain_lang = explain;
      }
      if (reminder !== undefined) {
        patch.reminder_time = reminder;
      }
      if (Object.keys(patch).length === 0) {
        return true;
      }
      return save(patch);
    });
  });

  const shownReminder = reminder === undefined ? values.reminder_time : reminder;
  return (
    <div className="onboarding-stack">
      <SegmentedControl
        name="onboarding-explain"
        label={t("steps.4.explain")}
        value={explain ?? values.explain_lang}
        onChange={(next) => {
          setExplain(next);
        }}
        options={(["vi", "en", "both"] as const).map((code) => ({
          value: code,
          label: t(`explain.${code}`),
        }))}
      />
      <div className="onboarding-row">
        <TextField
          type="time"
          label={t("steps.4.reminder")}
          value={shownReminder ?? ""}
          onChange={(event) => {
            setReminder(event.target.value === "" ? null : event.target.value);
          }}
        />
        <Button
          variant="secondary"
          disabled={shownReminder === null}
          onClick={() => {
            setReminder(null);
          }}
        >
          {t("steps.4.noReminder")}
        </Button>
      </div>
      <TimeZoneLine />
    </div>
  );
}

export function StepLevels({ register }: StepApi) {
  const { t } = useTranslation("onboarding");
  const placement = usePlacement();
  useEffect(() => {
    register(() => Promise.resolve(true));
  });
  const failed = placement.isError;
  const data = placement.data;
  return (
    <div className="onboarding-stack">
      <p>{t("steps.5.lead")}</p>
      <LevelStrip />
      <section className="onboarding-card" aria-labelledby="onb-grammar">
        <div>
          <h2 id="onb-grammar">{t("steps.5.grammar")}</h2>
          {placement.isPending ? <p>{t("loading")}</p> : null}
          {failed ? <p>{t("steps.5.grammarUnavailable")}</p> : null}
          {data === undefined ? null : (
            <p>
              {data.state === "done" && data.level !== null
                ? t("steps.5.grammarDone", { level: data.level })
                : data.state === "skipped"
                  ? t("steps.5.grammarSkipped")
                  : t("steps.5.grammarNotDone")}
            </p>
          )}
          {failed ? null : (
            <Link to="/grammar/placement" className="ui-button ui-button--secondary">
              {t("steps.5.grammarDoNow")}
            </Link>
          )}
        </div>
      </section>
    </div>
  );
}
