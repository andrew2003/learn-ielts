import { useCallback, useState } from "react";

export const TOOLS_KEY = "learn-ielts:room-tools:v1";

export function readToolsHidden(): boolean {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(TOOLS_KEY) ?? "null");
    return (
      typeof parsed === "object" &&
      parsed !== null &&
      (parsed as { hidden?: unknown }).hidden === true
    );
  } catch {
    return false;
  }
}

export interface ToolsToggle {
  hidden: boolean;
  setHidden: (hidden: boolean) => void;
}

/** Whether the learner hid the audio bar of the Practice room; kept on this device. */
export function useToolsHidden(): ToolsToggle {
  const [hidden, setState] = useState(readToolsHidden);
  const setHidden = useCallback((next: boolean) => {
    setState(next);
    try {
      localStorage.setItem(TOOLS_KEY, JSON.stringify({ hidden: next }));
    } catch {
      /* The choice then lasts for this page load only. */
    }
  }, []);
  return { hidden, setHidden };
}
