import { Badge, Button, CheckboxField, Notice, SegmentedControl, TextField } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { Page } from "../../app/Page";
import { ExamLocked } from "./ExamLocked";
import { filled, fromFile, fromPreview, fromText, rechecked, toCsv } from "./import-list";
import type { ImportRow, Source } from "./import-list";
import { intentKeys } from "./intent";
import { isLocked, onExamFound, orLocked, vocabKeys } from "./query";
import "./vocab.css";

const SHOWN = 50;
const REASONS = [
  "ALREADY_SAVED",
  "DUPLICATE_IN_LIST",
  "EMPTY_WORD",
  "INVALID_CHARS",
  "WORD_TOO_LONG",
  "MEANING_TOO_LONG",
] as const;

type Fault = "tooLarge" | "tooManyRows" | "badFile" | "empty" | "failed" | "expired" | "committed";

function faultOf(error: unknown): Fault {
  const code = error instanceof ApiError ? error.code : "";
  switch (code) {
    case "TOO_LARGE":
    case "PAYLOAD_TOO_LARGE":
      return "tooLarge";
    case "TOO_MANY_ROWS":
      return "tooManyRows";
    case "BAD_FILE":
      return "badFile";
    case "IMPORT_EXPIRED":
      return "expired";
    case "ALREADY_COMMITTED":
      return "committed";
    default:
      return "failed";
  }
}

interface Preview {
  importId: string;
  rows: ImportRow[];
  dirty: boolean;
}

interface Done {
  created: number;
  merged: number;
  skipped: number;
}

function RowEditor({
  row,
  number,
  busy,
  onChange,
}: {
  row: ImportRow;
  number: number;
  /** The reply replaces the rows, so nothing typed meanwhile would be kept. */
  busy: boolean;
  onChange: (next: ImportRow, text: boolean) => void;
}) {
  const { t } = useTranslation("vocab");
  const reason = REASONS.find((known) => known === row.code);
  const blocked = row.status === "error";
  return (
    <li className="vocab-card">
      <p className="vocab-row">
        <strong>{t("import.row", { n: number })}</strong>
        <Badge tone={row.status === "new" ? "neutral" : "warning"}>
          {t(`import.status.${row.status}`)}
        </Badge>
      </p>
      {row.code === null ? null : (
        <p>{reason === undefined ? t("import.reason.other") : t(`import.reason.${reason}`)}</p>
      )}
      <TextField
        label={t("import.word", { n: number })}
        value={row.word}
        readOnly={busy}
        onChange={(event) => {
          const cut = { ...row.cut, word: false };
          onChange({ ...row, word: event.target.value, edited: true, cut }, true);
        }}
      />
      <TextField
        label={t("import.meaning", { n: number })}
        value={row.meaning}
        readOnly={busy}
        onChange={(event) => {
          const cut = { ...row.cut, meaning: false };
          onChange({ ...row, meaning: event.target.value, edited: true, cut }, true);
        }}
      />
      <CheckboxField
        label={t("import.include", { n: number })}
        checked={row.include}
        disabled={blocked}
        onChange={(event) => {
          onChange({ ...row, include: event.target.checked }, false);
        }}
      />
    </li>
  );
}

export function ImportListPage() {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  const [write] = useState(intentKeys);
  const [mode, setMode] = useState<"paste" | "file">("paste");
  const [text, setText] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [done, setDone] = useState<Done | null>(null);
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);
  const [shown, setShown] = useState(SHOWN);
  const [onlyProblems, setOnlyProblems] = useState(false);
  const [locked, setLocked] = useState(false);
  const working = useRef(false);
  const areaId = useId();
  const fileId = useId();

  useEffect(
    () =>
      onExamFound(() => {
        setLocked(true);
        setPreview(null);
        setText("");
        setFile(null);
      }),
    [],
  );

  /** One request at a time, so a double click saves once. */
  const run = async (action: () => Promise<void>) => {
    if (working.current) {
      return;
    }
    working.current = true;
    setBusy(true);
    setFault(null);
    try {
      await action();
    } catch (error) {
      setFault(faultOf(error));
    } finally {
      working.current = false;
      setBusy(false);
    }
  };

  const ask = async (source: Source, sentRows: ImportRow[] | null) => {
    if ("problem" in source) {
      setFault(source.problem);
      return;
    }
    const { request } = source;
    const answer = await orLocked(write(request, (key) => api.previewCardImport(request, key)));
    if (isLocked(answer)) {
      return;
    }
    if (answer.rows.length === 0) {
      setFault("empty");
      return;
    }
    setPreview({
      importId: answer.import_id,
      rows: sentRows === null ? answer.rows.map(fromPreview) : rechecked(sentRows, answer.rows),
      dirty: false,
    });
  };

  const start = () =>
    run(async () => {
      const source =
        mode === "paste"
          ? fromText("paste", text)
          : file === null
            ? { problem: "empty" as const }
            : await fromFile(file);
      setShown(SHOWN);
      setOnlyProblems(false);
      await ask(source, null);
    });

  const check = (current: Preview) =>
    run(async () => {
      const rows = filled(current.rows);
      await ask(rows.length === 0 ? { problem: "empty" } : fromText("csv", toCsv(rows)), rows);
    });

  const save = (current: Preview) =>
    run(async () => {
      const skip = current.rows.filter((row) => !row.include).map((row) => row.n);
      try {
        const result = await orLocked(
          write([current.importId, skip], (key) =>
            api.commitCardImport(current.importId, skip, key),
          ),
        );
        if (isLocked(result)) {
          return;
        }
        setDone(result);
        setPreview(null);
      } catch (error) {
        const found = faultOf(error);
        if (found === "expired") {
          // The edits stay; checking again makes a new preview.
          setPreview({ ...current, dirty: true });
        } else if (found === "committed") {
          setPreview(null);
          setText("");
        }
        throw error;
      } finally {
        void queries.invalidateQueries({ queryKey: vocabKeys.all });
      }
    });

  const change = (index: number, next: ImportRow, retyped: boolean) => {
    setPreview((current) =>
      current === null
        ? null
        : {
            ...current,
            dirty: current.dirty || retyped,
            rows: current.rows.map((row, at) => (at === index ? next : row)),
          },
    );
  };
  const include = (test: (row: ImportRow) => boolean, value: boolean) => {
    setPreview((current) =>
      current === null
        ? null
        : {
            ...current,
            rows: current.rows.map((row) =>
              row.status !== "error" && test(row) ? { ...row, include: value } : row,
            ),
          },
    );
  };

  const source = () => (
    <form
      className="vocab-stack"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        void start();
      }}
    >
      <SegmentedControl
        label={t("import.source")}
        name="import-source"
        value={mode}
        onChange={(next) => {
          setMode(next === "file" ? "file" : "paste");
          setFault(null);
        }}
        options={[
          { value: "paste", label: t("import.paste") },
          { value: "file", label: t("import.file") },
        ]}
      />
      {mode === "paste" ? (
        <div className="ui-field">
          <label className="ui-field__label" htmlFor={areaId}>
            {t("import.text")}
          </label>
          <div id={`${areaId}-hint`} className="ui-field__hint">
            {t("import.textHint")}
          </div>
          <textarea
            id={areaId}
            className="vocab-textarea"
            aria-describedby={`${areaId}-hint`}
            value={text}
            onChange={(event) => {
              setText(event.target.value);
            }}
          />
        </div>
      ) : (
        <div className="ui-field">
          <label className="ui-field__label" htmlFor={fileId}>
            {t("import.fileLabel")}
          </label>
          <input
            id={fileId}
            type="file"
            accept=".csv,.txt,.xlsx"
            onChange={(event) => {
              setFile(event.target.files?.[0] ?? null);
              setFault(null);
            }}
          />
        </div>
      )}
      <div>
        <Button type="submit" loading={busy}>
          {t("import.preview")}
        </Button>
      </div>
    </form>
  );

  const table = (current: Preview) => {
    const count = (status: ImportRow["status"]) =>
      current.rows.filter((row) => row.status === status).length;
    const listed = current.rows
      .map((row, index) => ({ row, index }))
      .filter(({ row }) => !onlyProblems || row.status === "error");
    const chosen = current.rows.filter((row) => row.include).length;
    return (
      <>
        <p>
          {t("import.counts", { created: count("new"), dup: count("dup"), error: count("error") })}
        </p>
        <div className="vocab-row">
          <Button
            variant="secondary"
            onClick={() => {
              include((row) => row.status === "dup", false);
            }}
          >
            {t("import.leaveDup")}
          </Button>
          <Button
            variant="secondary"
            onClick={() => {
              include(() => true, true);
            }}
          >
            {t("import.includeAll")}
          </Button>
          <CheckboxField
            label={t("import.onlyProblems")}
            checked={onlyProblems}
            onChange={(event) => {
              setOnlyProblems(event.target.checked);
              setShown(SHOWN);
            }}
          />
        </div>
        <ul className="vocab-list" aria-label={t("import.rows")}>
          {listed.slice(0, shown).map(({ row, index }) => (
            <RowEditor
              key={index}
              row={row}
              number={index + 1}
              busy={busy}
              onChange={(next, retyped) => {
                change(index, next, retyped);
              }}
            />
          ))}
        </ul>
        {listed.length > shown ? (
          <div>
            <Button
              variant="secondary"
              onClick={() => {
                setShown((value) => value + SHOWN);
              }}
            >
              {t("import.more")}
            </Button>
          </div>
        ) : null}
        {current.dirty ? <p role="status">{t("import.changed")}</p> : null}
        <div>
          {current.dirty ? (
            <Button loading={busy} onClick={() => void check(current)}>
              {t("import.check")}
            </Button>
          ) : (
            <Button loading={busy} disabled={chosen === 0} onClick={() => void save(current)}>
              {t("import.save", { count: chosen })}
            </Button>
          )}
        </div>
      </>
    );
  };

  const body = () => {
    if (locked) {
      return <ExamLocked />;
    }
    if (done !== null) {
      return (
        <>
          <Notice kind="success">
            <p role="status">{t("import.done", { ...done })}</p>
          </Notice>
          <div>
            <Button
              variant="secondary"
              onClick={() => {
                setDone(null);
                setText("");
                setFile(null);
              }}
            >
              {t("import.another")}
            </Button>
          </div>
        </>
      );
    }
    return preview === null ? source() : table(preview);
  };

  return (
    <Page title={t("import.title")}>
      <div className="vocab-stack">
        {fault === null || locked ? null : <Notice kind="error">{t(`import.${fault}`)}</Notice>}
        {body()}
        <Link className="vocab-tap" to="/vocabulary/words">
          {t("toWords")}
        </Link>
      </div>
    </Page>
  );
}
