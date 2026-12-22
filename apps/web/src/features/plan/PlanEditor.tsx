import { Button, Notice, TextField } from "@learn-ielts/ui";
import { useState } from "react";
import type { SyntheticEvent } from "react";
import { useTranslation } from "react-i18next";

import type { StudyPlan } from "../../api/daily";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { SKILLS } from "../errors/pattern-text";
import { hasFieldCode } from "../home/use-daily";
import { planBody, useSaveStudyPlan } from "./use-plan";

const SIMPLE_REASONS = ["BELOW_BAND_4", "NO_BANDS", "EXAM_SOON", "TARGET_FAR"];

function PlanReasonText({ reason }: { reason: StudyPlan["reasons"][number] }) {
  const { t } = useTranslation("plan");
  const skill = reason.params.skill;
  if (reason.code === "GAP_TO_TARGET") {
    return skill !== undefined && SKILLS.includes(skill)
      ? t("reason.GAP_TO_TARGET_SKILL", { skill: t(`skill.${skill}`) })
      : t("reason.GAP_TO_TARGET");
  }
  return SIMPLE_REASONS.includes(reason.code) ? t(`reason.${reason.code}`) : t("reason.UNKNOWN");
}

const whole = (text: string, min: number, max: number): boolean => {
  const value = Number(text);
  return Number.isInteger(value) && value >= min && value <= max;
};

/** The study plan with its reasons; the learner can change it and save their own. */
export function PlanEditor({ plan, examDate }: { plan: StudyPlan; examDate: string | null }) {
  const { t } = useTranslation("plan");
  const save = useSaveStudyPlan();
  const online = useOnlineStatus();
  const [sessions, setSessions] = useState(String(plan.sessions_per_week));
  const [minutes, setMinutes] = useState(String(plan.minutes));
  const [date, setDate] = useState(plan.target_date ?? "");
  const [invalid, setInvalid] = useState<{ sessions?: boolean; minutes?: boolean }>({});
  const [past, setPast] = useState(false);
  const [status, setStatus] = useState<"saved" | "failed" | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (event: SyntheticEvent) => {
    event.preventDefault();
    const wrong = {
      sessions: !whole(sessions, 1, 14),
      minutes: !whole(minutes, 5, 240),
    };
    setInvalid(wrong);
    setPast(false);
    setStatus(null);
    if (wrong.sessions || wrong.minutes) {
      return;
    }
    setBusy(true);
    try {
      await save(planBody(Number(sessions), Number(minutes), date, examDate));
      setStatus("saved");
    } catch (error) {
      if (hasFieldCode(error, "IN_PAST")) {
        setPast(true);
      } else {
        setStatus("failed");
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-labelledby="study-plan">
      <h2 id="study-plan">{t("title")}</h2>
      {plan.reasons.length === 0 ? null : (
        <ul aria-label={t("why")}>
          {plan.reasons.map((reason) => (
            <li key={reason.code}>
              <PlanReasonText reason={reason} />
            </li>
          ))}
        </ul>
      )}
      {plan.warnings.map((warning) => (
        <Notice key={warning.code} kind="warning">
          <PlanReasonText reason={warning} />
        </Notice>
      ))}
      <form onSubmit={(event) => void submit(event)} noValidate>
        <TextField
          type="number"
          inputMode="numeric"
          min={1}
          max={14}
          label={t("sessions")}
          value={sessions}
          error={invalid.sessions === true ? t("range", { min: 1, max: 14 }) : undefined}
          onChange={(event) => {
            setSessions(event.target.value);
          }}
        />
        <TextField
          type="number"
          inputMode="numeric"
          min={5}
          max={240}
          label={t("minutes")}
          value={minutes}
          error={invalid.minutes === true ? t("range", { min: 5, max: 240 }) : undefined}
          onChange={(event) => {
            setMinutes(event.target.value);
          }}
        />
        <TextField
          type="date"
          label={t("date")}
          value={date}
          error={past ? t("pastDate") : undefined}
          onChange={(event) => {
            setDate(event.target.value);
            setPast(false);
          }}
        />
        <Button type="submit" variant="secondary" loading={busy} disabled={!online}>
          {t("save")}
        </Button>
      </form>
      <p role="status">{status === "saved" ? t("saved") : ""}</p>
      {status === "failed" ? <Notice kind="error">{t("failed")}</Notice> : null}
    </section>
  );
}
