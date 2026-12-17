import { Button, Notice, SelectField } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Collocation, CollocationEditOp } from "../../api/collocations";
import { useApi } from "../../api/context";
import { TOPICS } from "../listening/practice/filters";
import { intentKeys } from "../vocab/intent";
import { isLocked, orLocked, vocabKeys } from "../vocab/query";
import { L1_MATCHES, lines, MAX_VARIANT_CHARS, MAX_VARIANTS, REGISTERS, STATES } from "./labels";

type Field = Exclude<CollocationEditOp["field"], "listen" | "state">;
type Kind = "topic" | "register" | "l1" | "text" | "list";

const FIELDS: readonly { field: Field; kind: Kind; max?: number }[] = [
  { field: "meaning_vi", kind: "text", max: 500 },
  { field: "meaning_en", kind: "text", max: 500 },
  { field: "topic", kind: "topic" },
  { field: "register", kind: "register" },
  { field: "l1_match", kind: "l1" },
  { field: "wrong_pairing", kind: "text", max: 100 },
  { field: "variants", kind: "list" },
  { field: "note", kind: "text", max: 2000 },
];

export const collocationKey = (id: string) => [...vocabKeys.all, "collocation", id] as const;

export const revisionOf = (item: Collocation, field: CollocationEditOp["field"]): number =>
  item.fields.find((info) => info.field === field)?.revision ?? 0;

function valueOf(item: Collocation, field: Field): string | string[] | null {
  if (field === "meaning_vi") {
    return item.meaning.vi;
  }
  if (field === "meaning_en") {
    return item.meaning.en;
  }
  return item[field];
}

interface Props {
  item: Collocation;
  onSaved: (item: Collocation) => void;
  onLocked: () => void;
}

/** Sends one edit; a change made elsewhere is loaded and reported. */
function useEdit({ item, onSaved, onLocked }: Props) {
  const api = useApi();
  const queries = useQueryClient();
  const [write] = useState(intentKeys);
  const [problem, setProblem] = useState<"conflict" | "saveFailed" | "variants" | null>(null);
  const [saving, setSaving] = useState(false);

  /** The revision to send next when the field was changed elsewhere; else `null` when done. */
  const send = async (op: CollocationEditOp): Promise<number | "done" | "failed"> => {
    setSaving(true);
    setProblem(null);
    try {
      const result = await orLocked(
        write([item.id, op], (key) => api.updateCollocation(item.id, [op], key)),
      );
      if (isLocked(result)) {
        onLocked();
        return "failed";
      }
      onSaved(result.collocation);
      const conflict = result.conflicts.find((entry) => entry.field === op.field);
      if (conflict === undefined) {
        return "done";
      }
      await queries.refetchQueries({ queryKey: collocationKey(item.id) });
      setProblem("conflict");
      return conflict.current_revision;
    } catch {
      setProblem("saveFailed");
      return "failed";
    } finally {
      setSaving(false);
    }
  };
  return { send, problem, setProblem, saving };
}

function Problem({ problem }: { problem: "conflict" | "saveFailed" | "variants" | null }) {
  const { t } = useTranslation("collocations");
  if (problem === null) {
    return null;
  }
  return problem === "conflict" ? (
    <Notice kind="warning">{t("card.conflict")}</Notice>
  ) : (
    <Notice kind="error">
      {problem === "variants" ? t("error.variants") : t("card.saveFailed")}
    </Notice>
  );
}

function Row({
  field,
  kind,
  max,
  ...props
}: Props & { field: Field; kind: Kind; max: number | undefined }) {
  const { t } = useTranslation("collocations");
  const { t: listening } = useTranslation("listening");
  const { item } = props;
  const { send, problem, setProblem, saving } = useEdit(props);
  // Kept here so that a reload changes neither the typed text nor the revision it was made from.
  const [editing, setEditing] = useState<{ draft: string; base: number } | null>(null);
  const editButton = useRef<HTMLButtonElement>(null);
  const closed = useRef(false);
  const areaId = useId();
  const value = valueOf(item, field);
  const name = t(`card.field.${field}`);
  const draft = editing?.draft ?? "";
  const setDraft = (text: string) => {
    setEditing((current) => (current === null ? null : { ...current, draft: text }));
  };
  const close = () => {
    closed.current = true;
    setEditing(null);
  };

  useEffect(() => {
    if (editing === null && closed.current) {
      closed.current = false;
      editButton.current?.focus();
    }
  }, [editing]);

  const save = async () => {
    if (editing === null) {
      return;
    }
    let next: string | string[] | null = draft.trim() === "" ? null : draft.trim();
    if (kind === "list") {
      const items = lines(draft);
      if (items.length > MAX_VARIANTS || items.some((entry) => entry.length > MAX_VARIANT_CHARS)) {
        setProblem("variants");
        return;
      }
      next = items;
    }
    const result = await send({ field, base_revision: editing.base, value: next });
    if (result === "done") {
      close();
    } else if (result !== "failed") {
      // The learner now knows about the other change: saving again replaces it.
      setEditing((current) => (current === null ? null : { ...current, base: result }));
    }
  };

  const entries = (): [string, string][] => {
    if (kind === "topic") {
      return TOPICS.map((code) => [code, listening(`practice.topic.${code}`)]);
    }
    if (kind === "register") {
      return REGISTERS.map((code) => [code, t(`register.${code}`)]);
    }
    return L1_MATCHES.map((code) => [code, t(`l1.${code}`)]);
  };

  const editor = () => {
    if (kind === "topic" || kind === "register" || kind === "l1") {
      return (
        <SelectField
          label={name}
          value={draft}
          onChange={(event) => {
            setDraft(event.target.value);
          }}
        >
          {kind === "l1" ? null : <option value="">{t("card.none")}</option>}
          {entries().map(([code, label]) => (
            <option key={code} value={code}>
              {label}
            </option>
          ))}
        </SelectField>
      );
    }
    return (
      <div className="ui-field">
        <label className="ui-field__label" htmlFor={areaId}>
          {name}
        </label>
        {kind === "list" ? <div className="ui-field__hint">{t("add.variantsHint")}</div> : null}
        <textarea
          id={areaId}
          className="vocab-textarea"
          value={draft}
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
    if (kind === "text") {
      return <span>{value}</span>;
    }
    return <span>{entries().find(([code]) => code === value)?.[1] ?? value}</span>;
  };

  return (
    <li className="vocab-card">
      <p>
        <strong>{name}</strong>
      </p>
      <Problem problem={problem} />
      {editing === null ? (
        <>
          <p>{shown()}</p>
          <div>
            <Button
              ref={editButton}
              variant="secondary"
              aria-label={t("card.edit", { field: name })}
              onClick={() => {
                setProblem(null);
                setEditing({
                  draft: Array.isArray(value) ? value.join("\n") : (value ?? ""),
                  base: revisionOf(item, field),
                });
              }}
            >
              {t("card.editShort")}
            </Button>
          </div>
        </>
      ) : (
        <>
          {editor()}
          <div className="vocab-row">
            <Button loading={saving} onClick={() => void save()}>
              {t("card.save")}
            </Button>
            <Button
              variant="secondary"
              onClick={() => {
                setProblem(null);
                close();
              }}
            >
              {t("cancel")}
            </Button>
          </div>
        </>
      )}
    </li>
  );
}

export function CollocationFields(props: Props) {
  return (
    <ul className="vocab-list">
      {FIELDS.map(({ field, kind, max }) => (
        <Row key={field} field={field} kind={kind} max={max} {...props} />
      ))}
    </ul>
  );
}

export function StateField(props: Props) {
  const { t } = useTranslation("collocations");
  const { send, problem } = useEdit(props);
  const { item } = props;
  return (
    <>
      <Problem problem={problem} />
      <SelectField
        label={t("card.state")}
        value={item.state}
        onChange={(event) => {
          const state = STATES.find((known) => known === event.target.value);
          if (state !== undefined) {
            void send({ field: "state", base_revision: revisionOf(item, "state"), value: state });
          }
        }}
      >
        {STATES.map((value) => (
          <option key={value} value={value}>
            {t(`state.${value}`)}
          </option>
        ))}
      </SelectField>
    </>
  );
}
