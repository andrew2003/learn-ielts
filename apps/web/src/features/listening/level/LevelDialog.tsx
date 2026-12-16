import { Button, Dialog, Notice } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { PlacementRequest } from "../../../api/learning";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import "../drills/drills.css";
import "./level.css";

const STEPS = [1, 2, 3] as const;
const RESULTS = ["yes", "partly", "no"] as const;
type Result = (typeof RESULTS)[number];

export interface LevelDialogProps {
  onClose: () => void;
  onPlace: (request: PlacementRequest) => void;
  saving: boolean;
  error: unknown;
}

/** Mounted each time it opens, so every check starts blank. */
export function LevelDialog({ onClose, onPlace, saving, error }: LevelDialogProps) {
  const { t } = useTranslation("listening");
  const online = useOnlineStatus();
  const [answers, setAnswers] = useState<Partial<Record<number, Result>>>({});
  const [missing, setMissing] = useState(false);
  const given = STEPS.flatMap((step) => {
    const result = answers[step];
    return result === undefined ? [] : [{ step, result }];
  });
  const complete = given.length === STEPS.length;

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
      title={t("level.check")}
      description={t("level.checkLead")}
      closeLabel={t("level.close")}
      footer={
        <>
          <Button
            variant="secondary"
            loading={saving}
            onClick={() => {
              onPlace({ skip: true });
            }}
          >
            {t("level.skip")}
          </Button>
          <Button
            variant="secondary"
            loading={saving}
            aria-disabled={complete ? undefined : true}
            onClick={() => {
              setMissing(!complete);
              if (complete) {
                onPlace({ answers: given });
              }
            }}
          >
            {t("level.save")}
          </Button>
        </>
      }
    >
      {online ? null : <Notice kind="warning">{t("level.offline")}</Notice>}
      {STEPS.map((step) => (
        <fieldset key={step} className="drill-choices level-step">
          <legend>{t(`level.statement.${String(step)}`)}</legend>
          {RESULTS.map((result) => (
            <label key={result}>
              <input
                type="radio"
                name={`level-${String(step)}`}
                checked={answers[step] === result}
                onChange={() => {
                  setAnswers((old) => ({ ...old, [step]: result }));
                }}
              />
              {t(`level.result.${result}`)}
            </label>
          ))}
        </fieldset>
      ))}
      {missing && !complete ? <p role="status">{t("level.needAll")}</p> : null}
      {error === null ? null : <QueryError error={error} />}
    </Dialog>
  );
}
