import {
  Button,
  CheckboxField,
  LoadingState,
  Notice,
  SegmentedControl,
  SelectField,
} from "@learn-ielts/ui";
import { useState } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type { AccountSettings, SettingsInput } from "../../api/profile";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { LANGUAGES, LANGUAGE_CODES } from "../../i18n/setup";
import { FONT_SCALES, THEMES, useSettings } from "../../app/settings";
import type { FontScale, Theme } from "../../app/settings";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { deviceNever, writeTranscriptAfter } from "../diagnosis/prefs";
import { LevelStrip } from "../listening/level/LevelStrip";
import { OfflineSection } from "../offline/OfflineSection";
import { useStudyPlan } from "../plan/use-plan";
import { TimeZoneLine } from "./TimeZoneLine";
import { useAccountSettings, useProfile, useSaveSettings } from "./queries";
import { useStudyChoices } from "./use-study-choices";
import type { StudyField } from "./use-study-choices";
import "./settings.css";

const MINUTES = [10, 15, 20, 30, 45, 60, 90, 120];
const SESSIONS = Array.from({ length: 14 }, (_, index) => index + 1);
const LIMITS = Array.from({ length: 40 }, (_, index) => index + 1);
const REPLAYS = [0, 1, 2, 3, 4, 5];
const THEME_KEYS = { light: "themeLight", dark: "themeDark", system: "themeSystem" } as const;
const DICTATION = ["auto", "words", "half", "full"] as const;

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section className="settings-section" aria-labelledby={id}>
      <h2 id={id}>{title}</h2>
      {children}
    </section>
  );
}

export function SettingsPage() {
  const { t } = useTranslation("settings");
  const settings = useAccountSettings();
  const profile = useProfile();
  const save = useSaveSettings();
  const plan = useStudyPlan();
  const study = useStudyChoices();
  const online = useOnlineStatus();
  const { language, setLanguage } = useSettings();
  const [status, setStatus] = useState<{ kind: "saved" | "failed"; field: string } | null>(null);
  const [, setCleared] = useState(0);

  if (settings.data === undefined) {
    return (
      <Page title={t("title")}>
        <div className="settings-stack">
          {settings.isError ? (
            <QueryError
              error={settings.error}
              onRetry={() => {
                void settings.refetch();
              }}
            />
          ) : online ? (
            <LoadingState label={t("loading")} retryLabel={t("retry")} />
          ) : (
            <Notice kind="warning">{t("offline")}</Notice>
          )}
          <OfflineSection key="offline" />
        </div>
      </Page>
    );
  }
  const values: AccountSettings = settings.data.data;

  const change = async (patch: SettingsInput, field: string) => {
    setStatus(null);
    const ok = await save(patch, { label: t(`fields.${field}`) });
    setStatus({ kind: ok ? "saved" : "failed", field });
  };
  const profileData = profile.data?.data;
  const planData = plan.data;
  const minutes = study.minutes ?? planData?.minutes ?? profileData?.minutes_per_day ?? 20;
  const days = study.days ?? planData?.sessions_per_week ?? profileData?.days_per_week ?? 5;
  const changeStudy = async (field: StudyField, value: number): Promise<void> => {
    setStatus(null);
    const outcome = await study.choose(field, value);
    if (outcome === "superseded") {
      return;
    }
    // A failure of the other field stays on the screen until the next change.
    setStatus((current) =>
      outcome === "saved" && current?.kind === "failed" && current.field !== field
        ? current
        : { kind: outcome, field },
    );
  };
  const minuteOptions = MINUTES.includes(minutes)
    ? MINUTES
    : [...MINUTES, minutes].sort((a, b) => a - b);
  const studyLocked = !online || planData === undefined || profileData === undefined;
  const offline = !online;
  const failed =
    status?.kind === "failed" ? t("failed", { setting: t(`fields.${status.field}`) }) : null;

  return (
    <Page title={t("title")}>
      <div className="settings-stack">
        {offline ? <Notice kind="warning">{t("offline")}</Notice> : null}
        <p role="status">{status?.kind === "saved" ? t("saved") : ""}</p>
        {failed === null ? null : <Notice kind="error">{failed}</Notice>}

        <Section id="settings-study" title={t("study.title")}>
          <SegmentedControl
            name="settings-explain"
            label={t("fields.explain_lang")}
            value={values.explain_lang}
            onChange={(next) => {
              void change({ explain_lang: next }, "explain_lang");
            }}
            options={(["vi", "en", "both"] as const).map((code) => ({
              value: code,
              label: t(`explain.${code}`),
            }))}
          />
          <SelectField
            label={t("fields.minutes_per_day")}
            value={String(minutes)}
            disabled={studyLocked}
            onChange={(event) => {
              void changeStudy("minutes_per_day", Number(event.target.value));
            }}
          >
            {minuteOptions.map((value) => (
              <option key={value} value={value}>
                {t("minutesOption", { count: value })}
              </option>
            ))}
          </SelectField>
          <SelectField
            label={t("fields.days_per_week")}
            value={String(days)}
            disabled={studyLocked}
            onChange={(event) => {
              void changeStudy("days_per_week", Number(event.target.value));
            }}
          >
            {SESSIONS.map((value) => (
              <option key={value} value={value}>
                {t("daysOption", { count: value })}
              </option>
            ))}
          </SelectField>
          {plan.isError ? (
            <QueryError error={plan.error} onRetry={() => void plan.refetch()} />
          ) : null}
          <SelectField
            label={t("fields.diagnose_limit")}
            hint={t("diagnoseHint")}
            value={String(values.diagnose_limit)}
            disabled={offline}
            onChange={(event) => {
              void change({ diagnose_limit: Number(event.target.value) }, "diagnose_limit");
            }}
          >
            {LIMITS.map((value) => (
              <option key={value} value={value}>
                {value}
              </option>
            ))}
          </SelectField>
          <SelectField
            label={t("fields.transcript_after_replays")}
            hint={t("transcriptHint")}
            value={String(values.transcript_after_replays)}
            disabled={offline}
            onChange={(event) => {
              void change(
                { transcript_after_replays: Number(event.target.value) },
                "transcript_after_replays",
              );
            }}
          >
            {REPLAYS.map((value) => (
              <option key={value} value={value}>
                {t("replaysOption", { count: value })}
              </option>
            ))}
          </SelectField>
          {deviceNever() ? (
            <div className="settings-row">
              <p>{t("transcriptNever")}</p>
              <Button
                variant="secondary"
                onClick={() => {
                  writeTranscriptAfter(
                    (REPLAYS.find((value) => value === values.transcript_after_replays) ?? 2) as 0,
                  );
                  setCleared((count) => count + 1);
                }}
              >
                {t("useAccountValue")}
              </Button>
            </div>
          ) : null}
          <SelectField
            label={t("fields.dictation_level")}
            value={values.dictation_level}
            disabled={offline}
            onChange={(event) => {
              void change(
                { dictation_level: event.target.value as AccountSettings["dictation_level"] },
                "dictation_level",
              );
            }}
          >
            {DICTATION.map((value) => (
              <option key={value} value={value}>
                {t(`dictation.${value}`)}
              </option>
            ))}
          </SelectField>
          <LevelStrip />
          <p>
            <Link to="/grammar/placement">{t("grammarCheck")}</Link>
          </p>
        </Section>

        <Section id="settings-display" title={t("display.title")}>
          <SegmentedControl
            name="settings-language"
            label={t("fields.language")}
            value={language}
            onChange={(next) => {
              setLanguage(next);
            }}
            options={LANGUAGES.map((code) => ({ value: code, label: LANGUAGE_CODES[code] }))}
          />
          <SegmentedControl
            name="settings-theme"
            label={t("fields.theme")}
            value={values.theme}
            onChange={(next: Theme) => {
              void change({ theme: next }, "theme");
            }}
            options={THEMES.map((code) => ({ value: code, label: t(THEME_KEYS[code]) }))}
          />
          <SegmentedControl
            name="settings-font"
            label={t("fields.font_scale")}
            value={String(values.font_scale)}
            onChange={(next) => {
              void change({ font_scale: Number(next) as FontScale }, "font_scale");
            }}
            options={FONT_SCALES.map((scale) => ({
              value: String(scale),
              label: `${String(scale)}%`,
            }))}
          />
          <p className="settings-sample">{t("sample")}</p>
          <CheckboxField
            label={t("fields.shortcuts")}
            hint={t("shortcutsHint")}
            checked={values.shortcuts}
            disabled={offline}
            onChange={(event) => {
              void change({ shortcuts: event.target.checked }, "shortcuts");
            }}
          />
        </Section>

        <Section id="settings-reminders" title={t("reminders.title")}>
          <div className="settings-row">
            <label className="ui-field__label" htmlFor="settings-reminder">
              {t("fields.reminder_time")}
            </label>
            <input
              id="settings-reminder"
              className="ui-field__input"
              type="time"
              value={values.reminder_time ?? ""}
              disabled={offline}
              onChange={(event) => {
                const value = event.target.value;
                if (value !== "") {
                  void change({ reminder_time: value }, "reminder_time");
                }
              }}
            />
            <Button
              variant="secondary"
              disabled={offline || values.reminder_time === null}
              onClick={() => {
                void change({ reminder_time: null }, "reminder_time");
              }}
            >
              {t("reminders.clear")}
            </Button>
          </div>
        </Section>

        <Section id="settings-account" title={t("account.title")}>
          <TimeZoneLine />
          <p>
            <Link to="/account/devices">{t("account.devices")}</Link>
          </p>
          <p>
            <Link to="/settings/privacy">{t("account.privacy")}</Link>
          </p>
        </Section>

        <OfflineSection key="offline" />
      </div>
    </Page>
  );
}
