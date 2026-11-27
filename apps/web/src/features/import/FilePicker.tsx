import { useState } from "react";
import type { DragEvent } from "react";
import { useTranslation } from "react-i18next";

import { ACCEPT_ATTRIBUTE } from "./upload/limits";

export interface FilePickerProps {
  onFiles: (files: File[]) => void;
}

/** Two inputs (files, photo) and a drop zone; the buttons are the keyboard way in. */
export function FilePicker({ onFiles }: FilePickerProps) {
  const { t } = useTranslation("import");
  const [over, setOver] = useState(false);

  const handleInput = (input: HTMLInputElement) => {
    const files = Array.from(input.files ?? []);
    input.value = "";
    if (files.length > 0) {
      onFiles(files);
    }
  };
  const handleDrop = (event: DragEvent) => {
    event.preventDefault();
    setOver(false);
    const files = Array.from(event.dataTransfer.files);
    if (files.length > 0) {
      onFiles(files);
    }
  };

  return (
    <section aria-labelledby="import-pick">
      <h2 id="import-pick">{t("pick.title")}</h2>
      <div
        className="import-drop"
        data-over={over ? "true" : undefined}
        role="group"
        aria-label={t("pick.dropLabel")}
        onDragOver={(event) => {
          event.preventDefault();
          setOver(true);
        }}
        onDragLeave={() => {
          setOver(false);
        }}
        onDrop={handleDrop}
      >
        <p className="import-drop__text">{over ? t("pick.dropActive") : t("pick.dropHint")}</p>
        <div className="import-actions">
          <label className="ui-button ui-button--primary import-file-button">
            <input
              type="file"
              multiple
              accept={ACCEPT_ATTRIBUTE}
              className="ui-visually-hidden"
              onChange={(event) => {
                handleInput(event.currentTarget);
              }}
            />
            {t("pick.choose")}
          </label>
          <label className="ui-button ui-button--secondary import-file-button">
            <input
              type="file"
              accept="image/*"
              capture="environment"
              className="ui-visually-hidden"
              onChange={(event) => {
                handleInput(event.currentTarget);
              }}
            />
            {t("pick.photo")}
          </label>
        </div>
      </div>
    </section>
  );
}
