import { Button } from "@learn-ielts/ui";
import { useId, useRef, useState } from "react";
import type { KeyboardEvent, RefObject } from "react";
import { useTranslation } from "react-i18next";

import { FONT_SCALES } from "../../app/settings";
import type { ToolsToggle } from "./practice/tools-store";
import type { RoomView } from "./useRoomView";
import { CONTRASTS } from "./view-settings";

export function ViewMenu({
  view,
  tools,
  buttonRef,
}: {
  view: RoomView;
  tools?: ToolsToggle;
  /** Lets the room return the focus here when a control it owns disappears. */
  buttonRef?: RefObject<HTMLButtonElement | null>;
}) {
  const { t } = useTranslation("room");
  const [open, setOpen] = useState(false);
  const own = useRef<HTMLButtonElement>(null);
  const button = buttonRef ?? own;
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
          {tools === undefined ? null : (
            <Button
              variant="secondary"
              onClick={() => {
                tools.setHidden(!tools.hidden);
              }}
            >
              {tools.hidden ? t("practice.tools.show") : t("practice.tools.hide")}
            </Button>
          )}
        </div>
      ) : null}
    </div>
  );
}
