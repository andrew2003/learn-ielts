import { Button, ConfirmDialog, Notice } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useStartExam } from "./use-start-exam";

const REASONS = ["MISSING_QUESTIONS", "MISSING_ANSWERS", "MISSING_AUDIO", "SKILL_NOT_AVAILABLE"];

export interface ExamStartProps {
  sectionId: string;
  skill: string;
  /** Codes that say why the exam cannot start; empty when it can. */
  lockReasons: string[];
}

export function ExamStart({ sectionId, skill, lockReasons }: ExamStartProps) {
  const { t } = useTranslation("library");
  const [asked, setAsked] = useState(false);
  const exam = useStartExam(sectionId);
  const locked = lockReasons.length > 0;
  const reasonId = `reason-${skill}`;
  const reasonText = (code: string) => t(`reason.${REASONS.includes(code) ? code : "UNKNOWN"}`);
  const problem = exam.problem;

  return (
    <>
      <Button
        loading={exam.starting}
        aria-disabled={locked ? true : undefined}
        aria-describedby={locked ? reasonId : undefined}
        onClick={() => {
          if (!locked) {
            setAsked(true);
          }
        }}
      >
        {t("sections.exam")}
      </Button>
      {locked ? (
        <ul id={reasonId} className="library-reasons">
          {lockReasons.map((reason) => (
            <li key={reason}>{reasonText(reason)}</li>
          ))}
        </ul>
      ) : null}
      {problem === null ? null : (
        <Notice kind={problem.kind === "reasons" ? "warning" : "error"}>
          {problem.kind === "reasons" ? (
            <ul role="alert" className="library-reasons">
              {(problem.codes.length > 0 ? problem.codes : ["UNKNOWN"]).map((code) => (
                <li key={code}>{reasonText(code)}</li>
              ))}
            </ul>
          ) : (
            <span role="alert">{t(`start.problem.${problem.kind}`)}</span>
          )}
          {problem.kind === "retry" ? (
            <Button
              variant="secondary"
              onClick={() => {
                void exam.start();
              }}
            >
              {t("start.retry")}
            </Button>
          ) : null}
        </Notice>
      )}
      <ConfirmDialog
        open={asked}
        onOpenChange={setAsked}
        title={t("start.title")}
        description={t("start.message")}
        closeLabel={t("start.close")}
        confirmLabel={t("start.confirm")}
        cancelLabel={t("start.cancel")}
        onConfirm={() => {
          setAsked(false);
          void exam.start();
        }}
      />
    </>
  );
}
