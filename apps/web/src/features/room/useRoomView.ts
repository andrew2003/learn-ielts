import { useCallback, useEffect, useRef, useState } from "react";

import { useSettings } from "../../app/settings";
import type { FontScale } from "../../app/settings";
import { readView, writeView } from "./view-settings";
import type { Contrast, ViewSettings } from "./view-settings";

export interface RoomView {
  size: FontScale;
  contrast: Contrast;
  setSize: (size: FontScale) => void;
  setContrast: (contrast: Contrast) => void;
}

/** Text size and contrast of the room: kept on this device, undone when the room closes. */
export function useRoomView(): RoomView {
  const { fontScale, setFontScale } = useSettings();
  const [view, setView] = useState<ViewSettings>(readView);
  const before = useRef(fontScale);

  useEffect(() => {
    const original = before.current;
    return () => {
      setFontScale(original);
    };
  }, [setFontScale]);

  useEffect(() => {
    if (view.size !== null) {
      setFontScale(view.size);
    }
  }, [view.size, setFontScale]);

  useEffect(() => {
    const root = document.documentElement;
    if (view.contrast === "default") {
      delete root.dataset["roomContrast"];
    } else {
      root.dataset["roomContrast"] = view.contrast;
    }
    return () => {
      delete root.dataset["roomContrast"];
    };
  }, [view.contrast]);

  const update = useCallback((change: Partial<ViewSettings>) => {
    setView((old) => {
      const next = { ...old, ...change };
      writeView(next);
      return next;
    });
  }, []);

  return {
    size: view.size ?? fontScale,
    contrast: view.contrast,
    setSize: (size) => {
      update({ size });
    },
    setContrast: (contrast) => {
      update({ contrast });
    },
  };
}
