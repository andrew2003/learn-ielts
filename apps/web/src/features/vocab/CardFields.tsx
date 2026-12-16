import { Badge, Button, Notice, SelectField, TextField, VisuallyHidden } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../api/context";
import type { Card, CardEditOp, CardField } from "../../api/vocabulary";
import { TOPICS } from "../listening/practice/filters";
import { intentKeys } from "./intent";
import { isLocked, orLocked, vocabKeys } from "./query";
import { PARTS_OF_SPEECH, posKey } from "./text";

const MAX_ITEMS = 30;
const MAX_ITEM = 200;
const CEFR = ["A1", "A2", "B1", "B2", "C1", "C2"] as const;

type Kind = "pos" | "cefr" | "topic" | "line" | "text" | "list";

const FIELDS: readonly { field: CardField; kind: Kind; max?: number }[] = [
  { field: "pos", kind: "pos" },
  { field: "ipa_uk", kind: "line", max: 60 },
  { field: "ipa_us", kind: "line", max: 60 },
  { field: "meaning_vi", kind: "text", max: 500 },
  { field: "meaning_en", kind: "text", max: 500 },
  { field: "word_family", kind: "list" },
  { field: "paraphrases", kind: "list" },
  { field: "collocations", kind: "list" },
  { field: "topic", kind: "topic" },
  { field: "cefr", kind: "cefr" },
  { field: "note", kind: "text", max: 2000 },
];

function valueOf(card: Card, field: CardField): string | string[] | null {
  if (field === "meaning_vi") {
    return card.meaning.vi;
  }
  if (field === "meaning_en") {
    return card.meaning.en;
  }
  return card[field];
}

const asDraft = (value: string | string[] | null): string =>
  Array.isArray(value) ? value.join("\n") : (value ?? "");

const lines = (draft: string): string[] =>
  draft
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "");

interface RowProps {
  card: Card;
  field: CardField;
  kind: Kind;
  max: number | undefined;
  onSaved: (card: Card) => void;
  onLocked: () => void;
}

function Row({ card, field, kind, max, onSaved, onLocked }: RowProps) {
  const { t } = useTranslation("vocab");
  const { t: listening } = useTranslation("listening");
  const api = useApi();
  const queries = useQueryClient();
  const [write] = useState(intentKeys);
  // Kept here so that a reload of the card changes neither the typed text nor the revision
  // the edit was made from.
  const [editing, setEditing] = useState<{ draft: string; base: number } | null>(null);
  const [problem, setProblem] = useState<"conflict" | "saveFailed" | "tooMany" | null>(null);
  const [saving, setSaving] = useState(false);
  const editButton = useRef<HTMLButtonElement>(null);
  const closed = useRef(false);
  const areaId = useId();
  const info = card.fields.find((item) => item.field === field);
  const value = valueOf(card, field);
  const name = t(`card.field.${field}`);
  const draft = editing?.draft ?? null;
  const setDraft = (text: string) => {
    setEditing((current) => (current === null ? null : { ...current, draft: text }));
  };
  const close = () => {
    closed.current = true;
    setEditing(null);
    setProblem(null);
  };

  // The editor and its buttons are gone: the focus goes back to where it started.
  useEffect(() => {
    if (editing === null && closed.current) {
      closed.current = false;
      editButton.current?.focus();
    }
  }, [editing]);

  const send = async (op: CardEditOp) => {
    setSaving(true);
    setProblem(null);
    try {
      const result = await orLocked(
        write([card.id, op], (key) => api.updateCard(card.id, [op], key)),
      );
      if (isLocked(result)) {
        onLocked();
        return;
      }
      onSaved(result.card);
      const conflict = result.conflicts.find((item) => item.field === field);
      if (conflict === undefined) {
        // "Restore previous" may be gone after this, so the focus moves to "Edit".
        editButton.current?.focus();
        close();
      } else {
        // The learner now knows about the other change: saving again replaces it.
        setEditing((current) =>
          current === null ? null : { ...current, base: conflict.current_revision },
        );
        await queries.refetchQueries({ queryKey: vocabKeys.card(card.id) });
        setProblem("conflict");
      }
    } catch {
      setProblem("saveFailed");
    } finally {
      setSaving(false);
    }
  };

  const save = () => {
    if (editing === null || draft === null) {
      return;
    }
    let next: string | string[] | null;
    if (kind === "list") {
      const items = lines(draft);
      if (items.length > MAX_ITEMS || items.some((item) => item.length > MAX_ITEM)) {
        setProblem("tooMany");
        return;
      }
      next = items.length === 0 ? null : items;
    } else {
      next = draft.trim() === "" ? null : draft.trim();
    }
    void send({ field, base_revision: editing.base, value: next });
  };

  const options = (entries: readonly (readonly [string, string])[]) => (
    <SelectField
      label={name}
      value={draft ?? ""}
      onChange={(event) => {
        setDraft(event.target.value);
      }}
    >
      <option value="">{t("card.none")}</option>
      {entries.map(([code, label]) => (
        <option key={code} value={code}>
          {label}
        </option>
      ))}
    </SelectField>
  );

  const editor = () => {
    if (kind === "pos") {
      return options(PARTS_OF_SPEECH.map((code) => [code, t(posKey(code))]));
    }
    if (kind === "cefr") {
      return options(CEFR.map((code) => [code, code]));
    }
    if (kind === "topic") {
      return options(TOPICS.map((code) => [code, listening(`practice.topic.${code}`)]));
    }
    if (kind === "line") {
      return (
        <TextField
          label={name}
          value={draft ?? ""}
          maxLength={max}
          onChange={(event) => {
            setDraft(event.target.value);
          }}
        />
      );
    }
    return (
      <div className="ui-field">
        <label className="ui-field__label" htmlFor={areaId}>
          {name}
        </label>
        {kind === "list" ? <div className="ui-field__hint">{t("card.listHint")}</div> : null}
        <textarea
          id={areaId}
          className="vocab-textarea"
          value={draft ?? ""}
          maxLength={max}
          onChange={(event) => {
            setDraft(event.target.value);
          }}
        />
      </div>
    );
  };

  const shown = () => {
    if (value === null || value.length === 0) {
      return <span className="vocab-muted">{t("card.empty")}</span>;
    }
    if (Array.isArray(value)) {
      return <span>{value.join(", ")}</span>;
    }
    if (kind === "pos") {
      return <span>{t(posKey(value))}</span>;
    }
    if (kind === "topic") {
      const code = TOPICS.find((known) => known === value);
      return <span>{code === undefined ? value : listening(`practice.topic.${code}`)}</span>;
    }
    return <span>{value}</span>;
  };

  return (
    <li className="vocab-card">
      <p className="vocab-row">
        <strong>{name}</strong>
        {info === undefined ? null : (
          <Badge tone={info.source === "ai" ? "ai" : "neutral"}>
            {t(`card.source.${info.source}`)}
          </Badge>
        )}
      </p>
      {problem === "conflict" ? <Notice kind="warning">{t("card.conflict")}</Notice> : null}
      {problem === "saveFailed" ? <Notice kind="error">{t("card.saveFailed")}</Notice> : null}
      {problem === "tooMany" ? <Notice kind="error">{t("card.tooMany")}</Notice> : null}
      {draft === null ? (
        <>
          <p>{shown()}</p>
          <div className="vocab-row">
            <Button
              ref={editButton}
              variant="secondary"
              aria-label={t("card.edit", { field: name })}
              onClick={() => {
                setProblem(null);
                setEditing({ draft: asDraft(value), base: info?.revision ?? 0 });
              }}
            >
              {t("card.editShort")}
            </Button>
            {info?.can_restore === true ? (
              <Button
                variant="secondary"
                loading={saving}
                onClick={() =>
                  void send({ field, base_revision: info.revision, restore_previous: true })
                }
              >
                {t("card.restoreShort")}
                <VisuallyHidden>{` ${name}`}</VisuallyHidden>
              </Button>
            ) : null}
          </div>
        </>
      ) : (
        <>
          {editor()}
          <div className="vocab-row">
            <Button loading={saving} onClick={save}>
              {t("card.save")}
            </Button>
            <Button variant="secondary" onClick={close}>
              {t("cancel")}
            </Button>
          </div>
        </>
      )}
    </li>
  );
}

export function CardFields({
  card,
  onSaved,
  onLocked,
}: {
  card: Card;
  onSaved: (card: Card) => void;
  onLocked: () => void;
}) {
  return (
    <ul className="vocab-list">
      {FIELDS.map(({ field, kind, max }) => (
        <Row
          key={field}
          card={card}
          field={field}
          kind={kind}
          max={max}
          onSaved={onSaved}
          onLocked={onLocked}
        />
      ))}
    </ul>
  );
}
