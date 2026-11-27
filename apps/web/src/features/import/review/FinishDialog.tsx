import { Button, CheckboxField, Dialog, Notice } from "@learn-ielts/ui";
import { useId } from "react";
import { useTranslation } from "react-i18next";

import type { Finish } from "./use-finish";

export interface FinishDialogProps {
  count: number;
  finish: Pick<
    Finish,
    "phase" | "problem" | "acknowledged" | "setAcknowledged" | "close" | "confirm"
  >;
}

export function FinishDialog({ count, finish }: FinishDialogProps) {
  const { t } = useTranslation("import-review");
  const lockedId = useId();
  const sending = finish.phase === "sending";
  const needsAck = count > 0;
  return (
    <Dialog
      open={finish.phase === "choosing" || sending}
      onOpenChange={(open) => {
        if (!open) {
          finish.close();
        }
      }}
      title={t("finish.title")}
      description={t("finish.description")}
      closeLabel={t("finish.close")}
      footer={
        <>
          <Button variant="secondary" disabled={sending} onClick={finish.close}>
            {t("finish.cancel")}
          </Button>
          <Button
            loading={sending}
            disabled={needsAck && !finish.acknowledged}
            onClick={() => {
              finish.confirm(count);
            }}
          >
            {t(finish.problem === "RETRY" ? "finish.retry" : "finish.confirm")}
          </Button>
        </>
      }
    >
      <fieldset className="review-finish__who">
        <legend>{t("finish.who")}</legend>
        <label className="review-finish__option">
          <input type="radio" name="visibility" value="private" checked readOnly />
          {t("finish.private")}
        </label>
        <label className="review-finish__option">
          <input
            type="radio"
            name="visibility"
            value="contribute"
            checked={false}
            readOnly
            disabled
            aria-describedby={lockedId}
          />
          {t("finish.contribute")}
        </label>
        <p id={lockedId} className="review-finish__note">
          {t("finish.contributeLocked")}
        </p>
        <p className="review-finish__note">{t("finish.alwaysPrivate")}</p>
      </fieldset>
      {needsAck ? (
        <>
          <Notice kind="warning">
            <p>{t("finish.warning", { count })}</p>
          </Notice>
          <CheckboxField
            label={t("finish.acknowledge")}
            checked={finish.acknowledged}
            disabled={sending}
            onChange={(event) => {
              finish.setAcknowledged(event.target.checked);
            }}
          />
        </>
      ) : null}
      {finish.problem === null ? null : (
        <p className="review-finish__error" role="alert">
          {t(`finish.problem.${finish.problem}`)}
        </p>
      )}
    </Dialog>
  );
}
