import { FONT_SCALES } from "../../app/settings";
import type { FontScale } from "../../app/settings";

export const VIEW_KEY = "learn-ielts:room-view";

export const CONTRASTS = ["default", "bw", "wb", "yb"] as const;
export type Contrast = (typeof CONTRASTS)[number];

/** `size` null keeps the size the app already uses. */
export interface ViewSettings {
  size: FontScale | null;
  contrast: Contrast;
}

export const DEFAULT_VIEW: ViewSettings = { size: null, contrast: "default" };

const isScale = (value: unknown): value is FontScale =>
  typeof value === "number" && (FONT_SCALES as readonly number[]).includes(value);
const isContrast = (value: unknown): value is Contrast =>
  typeof value === "string" && (CONTRASTS as readonly string[]).includes(value);

/** The view of this device; a missing or bad value gives the defaults. */
export function readView(): ViewSettings {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(VIEW_KEY) ?? "null");
    if (typeof parsed !== "object" || parsed === null) {
      return DEFAULT_VIEW;
    }
    const record = parsed as Record<string, unknown>;
    return {
      size: isScale(record["size"]) ? record["size"] : null,
      contrast: isContrast(record["contrast"]) ? record["contrast"] : "default",
    };
  } catch {
    return DEFAULT_VIEW;
  }
}

export function writeView(view: ViewSettings): void {
  try {
    localStorage.setItem(VIEW_KEY, JSON.stringify(view));
  } catch {
    /* The choice only lasts for this visit. */
  }
}
