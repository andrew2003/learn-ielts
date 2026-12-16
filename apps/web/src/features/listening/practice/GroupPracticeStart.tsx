import { Button, Dialog, Notice } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useOnlineStatus } from "../../../app/useOnlineStatus";
import type { PracticeOptions } from "../../library/use-start-exam";
import { useGroupStart } from "./use-group-start";

const TIMERS = [0, 10, 20, 30, 40] as const;
const POLICIES = ["after_group", "after_question", "at_end"] as const;

export interface GroupPracticeStartProps {
  sectionId: string;
  positions: readonly number[];
}

/** The options dialog and the button that practise the ticked groups. */
export function GroupPracticeStart({ sectionId, positions }: GroupPracticeStartProps) {
  const { t } = useTranslation("listening");
  const { t: lib } = useTranslation("library");
  const [open, setOpen] = useState(false);
  const [minutes, setMinutes] = useState<(typeof TIMERS)[number]>(0);
  const [reveal, setReveal] = useState<PracticeOptions["reveal"]>("after_group");
  const practice = useGroupStart(sectionId);
  const online = useOnlineStatus();
  return (
    <>
      <Button
        variant="secondary"
        loading={practice.starting}
        disabled={positions.length === 0 || !online}
        onClick={() => {
          setOpen(true);
        }}
      >
        {t("practice.start", { count: positions.length })}
      </Button>
      {practice.problem === null ? null : (
        <Notice kind="error">
          <span role="alert">
            {lib(
              `start.problem.${practice.problem.kind === "reasons" ? "retry" : practice.problem.kind}`,
            )}
          </span>
        </Notice>
      )}
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title={lib("practiceStart.title")}
        description={t("practice.dialogMessage")}
        closeLabel={lib("start.close")}
        footer={
          <>
            <Button
              variant="secondary"
              onClick={() => {
                setOpen(false);
              }}
            >
              {lib("start.cancel")}
            </Button>
            <Button
              onClick={() => {
                setOpen(false);
                void practice.start(positions, {
                  reveal,
                  ...(minutes === 0 ? {} : { timer_ms: minutes * 60_000 }),
                });
              }}
            >
              {lib("practiceStart.confirm")}
            </Button>
          </>
        }
      >
        <fieldset>
          <legend>{lib("practiceStart.timer")}</legend>
          {TIMERS.map((value) => (
            <label key={value}>
              <input
                type="radio"
                name={`group-timer-${sectionId}`}
                checked={minutes === value}
                onChange={() => {
                  setMinutes(value);
                }}
              />
              {value === 0
                ? lib("practiceStart.timerNone")
                : lib("practiceStart.timerValue", { value })}
            </label>
          ))}
        </fieldset>
        <fieldset>
          <legend>{lib("practiceStart.reveal")}</legend>
          {POLICIES.map((value) => (
            <label key={value}>
              <input
                type="radio"
                name={`group-reveal-${sectionId}`}
                checked={reveal === value}
                onChange={() => {
                  setReveal(value);
                }}
              />
              {lib(`practiceStart.policy.${value}`)}
            </label>
          ))}
        </fieldset>
      </Dialog>
    </>
  );
}
