import { Button, Dialog, SelectField, TextField } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { DailyItemKind, DailyOp } from "../../api/daily";
import { ITEM_KINDS, kindKey } from "./items";

export type Editing =
  { mode: "add" } | { mode: "replace"; itemId: string } | { mode: "rebuild"; minutes: number };

const LENGTHS = [10, 20, 30, 45, 60, 90];
const MAX_MINUTES = 240;
const MIN_LENGTH = 5;
const DEFAULT_LENGTH = 30;

/** The planned time can fall outside what a new list may be asked for, for example after removals. */
const startLength = (editing: Editing): number =>
  editing.mode === "rebuild" && editing.minutes >= MIN_LENGTH && editing.minutes <= MAX_MINUTES
    ? editing.minutes
    : DEFAULT_LENGTH;

interface Props {
  editing: Editing | null;
  offline: boolean;
  onClose: () => void;
  onOp: (op: DailyOp) => void;
  onRebuild: (minutes: number) => void;
}

export function EditDialog({ editing, ...props }: Props) {
  return editing === null ? null : <Form editing={editing} {...props} />;
}

function Form({ editing, offline, onClose, onOp, onRebuild }: Props & { editing: Editing }) {
  const { t } = useTranslation("home");
  const [kind, setKind] = useState<DailyItemKind>("vocab_review");
  const [minutes, setMinutes] = useState("");
  const [length, setLength] = useState(() => startLength(editing));
  const [invalid, setInvalid] = useState(false);
  const lengths = LENGTHS.includes(length) ? LENGTHS : [...LENGTHS, length].sort((a, b) => a - b);

  const confirm = () => {
    if (editing.mode === "rebuild") {
      onRebuild(length);
    } else if (editing.mode === "replace") {
      onOp({ op: "replace", item_id: editing.itemId, kind });
    } else {
      const value = Number(minutes);
      if (minutes !== "" && (!Number.isInteger(value) || value < 1 || value > MAX_MINUTES)) {
        setInvalid(true);
        return;
      }
      onOp({ op: "add", kind, ...(minutes === "" ? {} : { minutes: value }) });
    }
    onClose();
  };

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
      title={t(`dialog.${editing.mode}.title`)}
      description={t(`dialog.${editing.mode}.lead`)}
      closeLabel={t("edit.close")}
      footer={
        <Button disabled={offline} onClick={confirm}>
          {editing.mode === "add"
            ? t("edit.confirmAdd")
            : editing.mode === "replace"
              ? t("edit.confirmReplace")
              : t("edit.confirmRebuild")}
        </Button>
      }
    >
      {editing.mode === "rebuild" ? (
        <SelectField
          label={t("edit.length")}
          value={String(length)}
          onChange={(event) => {
            setLength(Number(event.target.value));
          }}
        >
          {lengths.map((value) => (
            <option key={value} value={value}>
              {t("minutes", { count: value })}
            </option>
          ))}
        </SelectField>
      ) : (
        <SelectField
          label={t("edit.kind")}
          value={kind}
          onChange={(event) => {
            setKind(event.target.value as DailyItemKind);
          }}
        >
          {ITEM_KINDS.map((value) => (
            <option key={value} value={value}>
              {t(kindKey(value))}
            </option>
          ))}
        </SelectField>
      )}
      {editing.mode === "add" ? (
        <TextField
          type="number"
          inputMode="numeric"
          min={1}
          max={MAX_MINUTES}
          label={t("edit.minutes")}
          value={minutes}
          error={invalid ? t("edit.minutesError", { max: MAX_MINUTES }) : undefined}
          onChange={(event) => {
            setMinutes(event.target.value);
            setInvalid(false);
          }}
        />
      ) : null}
    </Dialog>
  );
}
