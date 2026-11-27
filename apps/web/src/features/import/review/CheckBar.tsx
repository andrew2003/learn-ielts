import { Button, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { CheckItem } from "./check-items";
import type { SectionEdits } from "./use-section-edits";

export interface CheckBarProps {
  items: readonly CheckItem[];
  /** Position of the selected question among the items, from 1; 0 when it is not one. */
  position: number;
  announcement: string;
  onStep: (direction: 1 | -1) => void;
  edits: Pick<
    SectionEdits,
    "save" | "unsent" | "online" | "undoBusy" | "undoNote" | "undo" | "retry"
  >;
}

export function CheckBar({ items, position, announcement, onStep, edits }: CheckBarProps) {
  const { t } = useTranslation("import-review");
  const { save, unsent, online } = edits;
  let saveText = "";
  if (save === "saving") {
    saveText = t("save.saving");
  } else if (unsent > 0) {
    saveText = online ? t("save.pending") : t("save.pendingOffline");
  } else if (save === "saved") {
    saveText = t("save.saved");
  }
  const none = items.length === 0;
  return (
    <div className="review-bar">
      <div className="review-bar__row">
        <p className="review-bar__save" role="status" aria-live="polite">
          {saveText}
        </p>
        {unsent > 0 && save !== "saving" ? (
          <Button variant="secondary" onClick={edits.retry}>
            {t("save.retry")}
          </Button>
        ) : null}
        <Button
          variant="secondary"
          disabled={unsent > 0 || edits.undoBusy || save === "saving"}
          onClick={edits.undo}
        >
          {t("save.undo")}
        </Button>
      </div>
      {edits.undoNote === null ? null : (
        <p className="review-bar__undo" role="status">
          {t(edits.undoNote === "nothing" ? "save.nothingToUndo" : "save.undoFailed")}
        </p>
      )}
      {none ? (
        <Notice kind="success">
          <p>{t("check.none")}</p>
        </Notice>
      ) : (
        <p className="review-bar__count">{t("check.count", { count: items.length })}</p>
      )}
      <div className="review-bar__row">
        <Button
          variant="secondary"
          disabled={none}
          onClick={() => {
            onStep(-1);
          }}
        >
          {t("check.previous")}
        </Button>
        <Button
          variant="secondary"
          disabled={none}
          onClick={() => {
            onStep(1);
          }}
        >
          {t("check.next")}
        </Button>
        {position > 0 ? (
          <span className="review-bar__position">
            {t("check.position", { k: position, n: items.length })}
          </span>
        ) : null}
      </div>
      <p className="ui-visually-hidden" role="status" aria-live="polite">
        {announcement}
      </p>
    </div>
  );
}
