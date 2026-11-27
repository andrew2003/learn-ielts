import { Button } from "@learn-ielts/ui";
import { useId, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { FONT_SCALES } from "../../app/settings";
import type { RoomView } from "./useRoomView";
import { CONTRASTS } from "./view-settings";

export function ViewMenu({ view }: { view: RoomView }) {
  const { t } = useTranslation("room");
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const base = useId();
  const panelId = `${base}-panel`;

  const close = () => {
    setOpen(false);
    button.current?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      close();
    }
  };

  return (
    <div className="room-view" onKeyDown={onKeyDown}>
      <Button
        ref={button}
        variant="secondary"
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => {
          setOpen((old) => !old);
        }}
      >
        {t("view.button")}
      </Button>
      {open ? (
        <div id={panelId} className="room-view__panel" role="group" aria-label={t("view.title")}>
          <fieldset className="room-view__group">
            <legend>{t("view.size")}</legend>
            {FONT_SCALES.map((scale) => (
              <label key={scale} className="room-view__option">
                <input
                  type="radio"
                  name={`${base}-size`}
                  value={scale}
                  checked={view.size === scale}
                  onChange={() => {
                    view.setSize(scale);
                  }}
                />
                {t("view.sizeValue", { value: scale })}
              </label>
            ))}
          </fieldset>
          <fieldset className="room-view__group">
            <legend>{t("view.contrast")}</legend>
            {CONTRASTS.map((contrast) => (
              <label key={contrast} className="room-view__option">
                <input
                  type="radio"
                  name={`${base}-contrast`}
                  value={contrast}
                  checked={view.contrast === contrast}
                  onChange={() => {
                    view.setContrast(contrast);
                  }}
                />
                {t(`view.contrasts.${contrast}`)}
              </label>
            ))}
          </fieldset>
        </div>
      ) : null}
    </div>
  );
}
