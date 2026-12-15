import { useEffect, useRef } from "react";

export type ListeningKey = "toggle" | "back" | "forward" | "setA" | "setB" | "slower" | "faster";
export type ToolKey = ListeningKey | "previous" | "next" | "repeat" | "help";

const KEYS: Record<string, ListeningKey> = {
  " ": "toggle",
  ArrowLeft: "back",
  ArrowRight: "forward",
  a: "setA",
  b: "setB",
  "[": "slower",
  "]": "faster",
};

const TOOL_KEYS: Record<string, ToolKey> = {
  ...KEYS,
  ArrowUp: "previous",
  ArrowDown: "next",
  r: "repeat",
  "?": "help",
};

const FIELDS = "input, textarea, select, [contenteditable]";
const OWN_KEYS =
  "button, a[href], summary, [role=button], [role=tab], [role=radio], [role=option], [role=menuitem], [role=slider], [role=checkbox], [role=switch], [role=link]";

function inField(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  return target.matches(FIELDS) || target.closest("[contenteditable='true']") !== null;
}

/** A control that already uses Space, Enter or the arrows, or the question navigator. */
function onControl(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && target.closest(OWN_KEYS) !== null;
}

function keyOf<K extends string>(event: KeyboardEvent, map: Record<string, K>): K | null {
  if (
    event.defaultPrevented ||
    event.ctrlKey ||
    event.metaKey ||
    event.altKey ||
    inField(event.target) ||
    onControl(event.target)
  ) {
    return null;
  }
  return map[event.key.length === 1 ? event.key.toLowerCase() : event.key] ?? null;
}

export function listeningKeyOf(event: KeyboardEvent): ListeningKey | null {
  return keyOf(event, KEYS);
}

export function toolKeyOf(event: KeyboardEvent): ToolKey | null {
  return keyOf(event, TOOL_KEYS);
}

function useKeys<K extends string>(
  enabled: boolean,
  handler: (key: K) => void,
  read: (event: KeyboardEvent) => K | null,
): void {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(() => {
    if (!enabled) {
      return undefined;
    }
    const onKey = (event: KeyboardEvent) => {
      const key = read(event);
      if (key === null) {
        return;
      }
      event.preventDefault();
      latest.current(key);
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
    };
  }, [enabled, read]);
}

/**
 * Single-key shortcuts of the audio bar. They act only while the focus is on the page itself:
 * not in a field, not on a control that has its own keys, not with a modifier held.
 */
export function useListeningKeys(enabled: boolean, handler: (key: ListeningKey) => void): void {
  useKeys(enabled, handler, listeningKeyOf);
}

/** The same rules for the sentence tool, which also moves by sentence, repeats and opens help. */
export function useToolKeys(enabled: boolean, handler: (key: ToolKey) => void): void {
  useKeys(enabled, handler, toolKeyOf);
}
