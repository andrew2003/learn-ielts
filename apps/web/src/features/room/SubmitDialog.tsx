import { ConfirmDialog } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

export interface SubmitDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Numbers of the questions with no answer. */
  empty: readonly number[];
  /** Numbers of the questions marked for review. */
  marked: readonly number[];
  /** The exam audio is still playing: submitting stops it for good. */
  audioRunning: boolean;
  onConfirm: () => void;
}

const list = (numbers: readonly number[]) => numbers.join(", ");

export function SubmitDialog({
  open,
  onOpenChange,
  empty,
  marked,
  audioRunning,
  onConfirm,
}: SubmitDialogProps) {
  const { t } = useTranslation("room");
  return (
    <ConfirmDialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("submit.title")}
      description={t("submit.message")}
      closeLabel={t("submit.close")}
      confirmLabel={t("submit.confirm")}
      cancelLabel={t("submit.cancel")}
      onConfirm={onConfirm}
    >
      <ul className="room-submit__lines">
        <li>
          {empty.length > 0
            ? t("submit.empty", { count: empty.length, list: list(empty) })
            : t("submit.allAnswered")}
        </li>
        {marked.length > 0 ? (
          <li>{t("submit.marked", { count: marked.length, list: list(marked) })}</li>
        ) : null}
        {audioRunning ? <li>{t("submit.audio")}</li> : null}
      </ul>
    </ConfirmDialog>
  );
}
