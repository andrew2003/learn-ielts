import { deviceStorage } from "../../../app/preferences";

export const TOOL_SETTINGS_KEY = "learn-ielts:sentence-tool:v1";
export const RATES = [0.5, 0.75, 1, 1.25, 1.5, 2] as const;

export interface ToolSettings {
  showText: boolean;
  rate: number;
}

const DEFAULTS: ToolSettings = { showText: false, rate: 1 };

export function readToolSettings(storage: Storage | null = deviceStorage()): ToolSettings {
  try {
    const raw = storage?.getItem(TOOL_SETTINGS_KEY);
    if (raw === null || raw === undefined) {
      return DEFAULTS;
    }
    const value = JSON.parse(raw) as Record<string, unknown>;
    const rate = value["rate"];
    return {
      showText: value["showText"] === true,
      rate: typeof rate === "number" && RATES.some((r) => r === rate) ? rate : DEFAULTS.rate,
    };
  } catch {
    return DEFAULTS;
  }
}

export function writeToolSettings(
  settings: ToolSettings,
  storage: Storage | null = deviceStorage(),
): void {
  try {
    storage?.setItem(TOOL_SETTINGS_KEY, JSON.stringify(settings));
  } catch {
    // The choice then lasts for this page load only.
  }
}
