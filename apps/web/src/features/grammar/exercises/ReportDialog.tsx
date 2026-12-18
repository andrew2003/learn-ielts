import { Button, Dialog } from "@learn-ielts/ui";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { errorText } from "../../../api/error-text";
import type { GrammarReportReason } from "../../../api/grammar";
import { useApi } from "../../../api/context";
import { uuidv7 } from "../../../api/uuid";
import { useToast } from "../../../app/toast";

const REASONS: GrammarReportReason[] = [
  "two_correct_answers",
  "wrong_answer",
  "typo",
  "unclear",
  "other",
];
const NOTE_LIMIT = 500;

export function ReportDialog({ exerciseId }: { exerciseId: string }) {
  const { t } = useTranslation("grammar");
  const { t: api } = useTranslation("api");
  const client = useApi();
  const toast = useToast();
  const group = useId();
  const noteId = useId();
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState<GrammarReportReason>("wrong_answer");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const send = async () => {
    setBusy(true);
    setError(null);
    try {
      await client.reportGrammarExercise(
        exerciseId,
        { reason, ...(note.trim() === "" ? {} : { note: note.trim() }) },
        uuidv7(),
      );
      setOpen(false);
      setNote("");
      toast(t("report.sent"));
    } catch (failure) {
      setError(errorText(api, failure));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Button
        variant="secondary"
        onClick={() => {
          setOpen(true);
        }}
      >
        {t("report.open")}
      </Button>
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title={t("report.title")}
        description={t("report.description")}
        closeLabel={t("close")}
        footer={
          <Button loading={busy} onClick={() => void send()}>
            {t("report.send")}
          </Button>
        }
      >
        <fieldset className="grammar-fieldset">
          <legend>{t("report.reason")}</legend>
          {REASONS.map((value) => (
            <label key={value} className="grammar-option">
              <input
                type="radio"
                name={group}
                checked={reason === value}
                onChange={() => {
                  setReason(value);
                }}
              />
              <span>{t(`report.reasons.${value}`)}</span>
            </label>
          ))}
        </fieldset>
        <label htmlFor={noteId} className="ui-field__label">
          {t("report.note")}
        </label>
        <textarea
          id={noteId}
          className="grammar-textarea"
          maxLength={NOTE_LIMIT}
          value={note}
          onChange={(event) => {
            setNote(event.target.value);
          }}
        />
        {error === null ? null : <p role="alert">{error}</p>}
      </Dialog>
    </>
  );
}
