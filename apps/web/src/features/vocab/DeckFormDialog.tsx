import { Button, Dialog, SelectField, TextField } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { DeckVisibility } from "../../api/vocabulary";
import { deckError } from "./deck-errors";
import type { DeckError } from "./deck-errors";

export const MAX_TITLE = 100;
const VISIBILITIES: readonly DeckVisibility[] = ["private", "contribute"];

export interface DeckFields {
  title: string;
  visibility: DeckVisibility;
}

interface DeckFormDialogProps {
  title: string;
  description: string;
  submitLabel: string;
  initial: DeckFields;
  onSubmit: (fields: DeckFields) => Promise<void>;
  onClose: () => void;
}

/** Mounted only while open, so every opening starts from `initial`. */
export function DeckFormDialog(props: DeckFormDialogProps) {
  const { title, description, submitLabel, initial, onSubmit, onClose } = props;
  const { t } = useTranslation("vocab");
  const [fields, setFields] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<DeckError | null>(null);
  const name = fields.title.trim();
  const submit = async () => {
    if (name === "" || busy) {
      return;
    }
    setBusy(true);
    setFailure(null);
    try {
      await onSubmit({ ...fields, title: name });
      onClose();
    } catch (error) {
      setFailure(deckError(error));
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
      title={title}
      description={description}
      closeLabel={t("close")}
    >
      <form
        className="vocab-stack"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <TextField
          label={t("decks.name")}
          value={fields.title}
          maxLength={MAX_TITLE}
          required
          onChange={(event) => {
            setFields({ ...fields, title: event.target.value });
          }}
        />
        <SelectField
          label={t("decks.visibility")}
          value={fields.visibility}
          {...(fields.visibility === "contribute" ? { hint: t("decks.contributeNote") } : {})}
          onChange={(event) => {
            const visibility = VISIBILITIES.find((value) => value === event.target.value);
            setFields({ ...fields, visibility: visibility ?? "private" });
          }}
        >
          {VISIBILITIES.map((value) => (
            <option key={value} value={value}>
              {t(`decks.visible.${value}`)}
            </option>
          ))}
        </SelectField>
        {failure === null ? null : <p role="alert">{t(`decks.error.${failure}`)}</p>}
        <div>
          <Button type="submit" loading={busy} disabled={name === ""}>
            {submitLabel}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
