import { Button, Dialog, Notice } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useStartExam } from "./use-start-exam";
import type { PracticeOptions } from "./use-start-exam";

const TIMERS = [0, 10, 20, 30, 40] as const;
const POLICIES = ["after_group", "after_question", "at_end"] as const;
const REASONS = ["MISSING_QUESTIONS", "MISSING_ANSWERS", "MISSING_AUDIO", "SKILL_NOT_AVAILABLE"];

export interface PracticeStartProps {
  sectionId: string;
  lockReasons: string[];
}

export function PracticeStart({ sectionId, lockReasons }: PracticeStartProps) {
  const { t } = useTranslation("library");
  const [open, setOpen] = useState(false);
  const [minutes, setMinutes] = useState<(typeof TIMERS)[number]>(0);
  const [reveal, setReveal] = useState<PracticeOptions["reveal"]>("after_group");
  const practice = useStartExam(sectionId);
  const locked = lockReasons.length > 0;
  const reasonText = (code: string) => t(`reason.${REASONS.includes(code) ? code : "UNKNOWN"}`);
  const problem = practice.problem;
  const reasons = problem?.kind === "reasons" ? problem.codes : [];
  return (
    <>
      <Button
        variant="secondary"
        loading={practice.starting}
        aria-disabled={locked ? true : undefined}
        onClick={() => {
          if (!locked) {
            setOpen(true);
          }
        }}
      >
        {t("sections.practice")}
      </Button>
      {problem === null ? null : (
        <Notice kind={problem.kind === "reasons" ? "warning" : "error"}>
          {problem.kind === "reasons" ? (
            <ul role="alert" className="library-reasons">
              {(reasons.length > 0 ? reasons : ["UNKNOWN"]).map((code) => (
                <li key={code}>{reasonText(code)}</li>
              ))}
            </ul>
          ) : (
            <span role="alert">{t(`start.problem.${problem.kind}`)}</span>
          )}
        </Notice>
      )}
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title={t("practiceStart.title")}
        description={t("practiceStart.message")}
        closeLabel={t("start.close")}
        footer={
          <>
            <Button
              variant="secondary"
              onClick={() => {
                setOpen(false);
              }}
            >
              {t("start.cancel")}
            </Button>
            <Button
              onClick={() => {
                setOpen(false);
                void practice.start({
                  reveal,
                  ...(minutes === 0 ? {} : { timer_ms: minutes * 60_000 }),
                });
              }}
            >
              {t("practiceStart.confirm")}
            </Button>
          </>
        }
      >
        <fieldset>
          <legend>{t("practiceStart.timer")}</legend>
          {TIMERS.map((value) => (
            <label key={value}>
              <input
                type="radio"
                name={`timer-${sectionId}`}
                checked={minutes === value}
                onChange={() => {
                  setMinutes(value);
                }}
              />
              {value === 0
                ? t("practiceStart.timerNone")
                : t("practiceStart.timerValue", { value })}
            </label>
          ))}
        </fieldset>
        <fieldset>
          <legend>{t("practiceStart.reveal")}</legend>
          {POLICIES.map((value) => (
            <label key={value}>
              <input
                type="radio"
                name={`reveal-${sectionId}`}
                checked={reveal === value}
                onChange={() => {
                  setReveal(value);
                }}
              />
              {t(`practiceStart.policy.${value}`)}
            </label>
          ))}
        </fieldset>
      </Dialog>
    </>
  );
}
