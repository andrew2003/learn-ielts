import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { MAX_NOTE } from "./model";

export const NOTE_PAUSE_MS = 800;

export interface NoteBoxProps {
  number: number;
  value: string;
  readOnly: boolean;
  autoFocus: boolean;
  onSave: (text: string) => void;
  onEscape: () => void;
}

/** One note a question: saved after a pause in typing and when the box loses focus. */
export function NoteBox({ number, value, readOnly, autoFocus, onSave, onEscape }: NoteBoxProps) {
  const { t } = useTranslation("room");
  const id = useId();
  const [text, setText] = useState(value);
  const saved = useRef(value);
  const latest = useRef(text);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const save = useRef(onSave);
  save.current = onSave;
  const node = useRef<HTMLTextAreaElement>(null);

  const commit = () => {
    if (timer.current !== null) {
      clearTimeout(timer.current);
      timer.current = null;
    }
    if (latest.current !== saved.current) {
      saved.current = latest.current;
      save.current(latest.current);
    }
  };

  useEffect(() => {
    if (value !== saved.current && timer.current === null) {
      saved.current = value;
      latest.current = value;
      setText(value);
    }
  }, [value]);

  useEffect(() => {
    if (autoFocus) {
      node.current?.focus();
    }
  }, [autoFocus]);

  useEffect(
    () => () => {
      if (timer.current !== null) {
        clearTimeout(timer.current);
        timer.current = null;
        if (latest.current !== saved.current) {
          save.current(latest.current);
        }
      }
    },
    [],
  );

  return (
    <div className="room-note">
      <label htmlFor={id}>{t("note.label", { number })}</label>
      <textarea
        id={id}
        ref={node}
        className="room-note__text"
        rows={3}
        maxLength={MAX_NOTE}
        value={text}
        disabled={readOnly}
        onChange={(event) => {
          latest.current = event.target.value;
          setText(event.target.value);
          if (timer.current !== null) {
            clearTimeout(timer.current);
          }
          timer.current = setTimeout(commit, NOTE_PAUSE_MS);
        }}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.stopPropagation();
            commit();
            onEscape();
          }
        }}
      />
    </div>
  );
}
