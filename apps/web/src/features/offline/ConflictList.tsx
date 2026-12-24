import { Button, Notice } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../api/context";
import { errorText } from "../../api/error-text";
import { deleteAnyway, dismiss, useMine as sendMine } from "./conflicts";
import { refreshAfterSync } from "./OfflineSync";
import type { FieldValue, StoredConflict } from "./store";

/** A question is shown once the server's side of it is known. */
export const openQuestions = (conflicts: readonly StoredConflict[]): StoredConflict[] =>
  conflicts.filter(
    (item) =>
      !(item.kind === "field" && item.theirs === undefined) &&
      !(item.kind === "edit_of_deleted" && item.alive === undefined),
  );

export function ConflictList({
  userId,
  conflicts,
}: {
  userId: string;
  conflicts: readonly StoredConflict[];
}) {
  const { t } = useTranslation("offline");
  const questions = openQuestions(conflicts);
  if (questions.length === 0) {
    return null;
  }
  return (
    <>
      <h3>{t("conflict.title")}</h3>
      <ul className="offline-conflicts">
        {questions.map((item) => (
          <li key={item.key} className="offline-conflict">
            <Question userId={userId} conflict={item} />
          </li>
        ))}
      </ul>
    </>
  );
}

const shown = (value: FieldValue, empty: string): string => {
  const text = Array.isArray(value) ? value.join(", ") : (value ?? "");
  return text === "" ? empty : text;
};

function Question({ userId, conflict }: { userId: string; conflict: StoredConflict }) {
  const { t } = useTranslation("offline");
  const { t: apiText } = useTranslation("api");
  const api = useApi();
  const queries = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const settle = async (action: () => Promise<void>) => {
    setBusy(true);
    setProblem(null);
    try {
      await action();
      await refreshAfterSync(queries);
    } catch (error) {
      setProblem(errorText(apiText, error));
    } finally {
      setBusy(false);
    }
  };
  const button = (label: string, action: () => Promise<void>) => (
    <Button
      variant="secondary"
      disabled={busy}
      onClick={() => {
        void settle(action);
      }}
    >
      {t(label)}
    </Button>
  );
  const keep = () => dismiss(conflict);

  let body;
  if (conflict.kind === "field") {
    body = (
      <>
        <p>{t("conflict.field", { word: conflict.label, field: t(`field.${conflict.field}`) })}</p>
        <dl className="offline-values">
          <dt>{t("conflict.theirs")}</dt>
          <dd>{shown(conflict.theirs ?? null, t("conflict.empty"))}</dd>
          <dt>{t("conflict.mine")}</dt>
          <dd>{shown(conflict.mine, t("conflict.empty"))}</dd>
        </dl>
        <div className="offline-row">
          {button("conflict.keepOther", keep)}
          {button("conflict.useMine", () => sendMine(api, userId, conflict))}
        </div>
      </>
    );
  } else if (conflict.kind === "delete_refused") {
    body = (
      <>
        <p>{t("conflict.deleteRefused", { word: conflict.label })}</p>
        <div className="offline-row">
          {button("conflict.keep", keep)}
          {button("conflict.deleteAnyway", () => deleteAnyway(api, userId, conflict))}
        </div>
      </>
    );
  } else if (conflict.kind === "edit_of_deleted" && conflict.alive === true) {
    body = (
      <>
        <p>{t("conflict.broughtBack", { word: conflict.label })}</p>
        <div className="offline-row">
          {button("conflict.keep", keep)}
          {button("conflict.delete", () => deleteAnyway(api, userId, conflict))}
        </div>
      </>
    );
  } else if (conflict.kind === "edit_of_deleted") {
    body = (
      <>
        <p>{t("conflict.stayedDeleted", { word: conflict.label })}</p>
        <dl className="offline-values">
          {conflict.mine.map((item) => (
            <div key={item.field}>
              <dt>{t(`field.${item.field}`)}</dt>
              <dd>{shown(item.value, t("conflict.empty"))}</dd>
            </div>
          ))}
        </dl>
        {button("conflict.close", keep)}
      </>
    );
  } else {
    body = (
      <>
        <p>
          {conflict.grammar
            ? t("conflict.rejectedAnswer")
            : t("conflict.rejected", { word: conflict.label })}
        </p>
        {button("conflict.close", keep)}
      </>
    );
  }
  return (
    <>
      {body}
      {problem === null ? null : <Notice kind="error">{problem}</Notice>}
    </>
  );
}
