import { Button } from "@learn-ielts/ui";
import type { Ref } from "react";
import { useTranslation } from "react-i18next";

export interface ToolsStripProps {
  readOnly: boolean;
  /** The current question carries a review flag. */
  marked: boolean;
  noteOpen: boolean;
  full: boolean;
  noteRef: Ref<HTMLButtonElement>;
  onHighlight: () => void;
  onClear: () => void;
  onToggleMark: () => void;
  onNote: () => void;
  /** Practice with its tools shown only. */
  onLookup?: (() => void) | undefined;
}

export function ToolsStrip({
  readOnly,
  marked,
  noteOpen,
  full,
  noteRef,
  onHighlight,
  onClear,
  onToggleMark,
  onNote,
  onLookup,
}: ToolsStripProps) {
  const { t } = useTranslation("room");
  return (
    <div className="room-tools" role="toolbar" aria-label={t("tools.label")}>
      <Button
        variant="secondary"
        disabled={readOnly}
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={onHighlight}
      >
        {t("tools.highlight")}
      </Button>
      <Button
        variant="secondary"
        disabled={readOnly}
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={onClear}
      >
        {t("tools.clear")}
      </Button>
      <Button variant="secondary" disabled={readOnly} aria-pressed={marked} onClick={onToggleMark}>
        {t("tools.mark")}
      </Button>
      <Button
        ref={noteRef}
        variant="secondary"
        disabled={readOnly}
        aria-expanded={noteOpen}
        onClick={onNote}
      >
        {t("tools.note")}
      </Button>
      {onLookup === undefined ? null : (
        <Button
          variant="secondary"
          onMouseDown={(event) => {
            event.preventDefault();
          }}
          onClick={onLookup}
        >
          {t("tools.lookup")}
        </Button>
      )}
      <span role="status" className="room-tools__status">
        {full ? t("tools.full") : ""}
      </span>
    </div>
  );
}
