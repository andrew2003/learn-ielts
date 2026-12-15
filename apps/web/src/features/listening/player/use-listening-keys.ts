import { useEffect, useRef } from "react";

export type ListeningKey = "toggle" | "back" | "forward" | "setA" | "setB" | "slower" | "faster";

const KEYS: Record<string, ListeningKey> = {
  " ": "toggle",
  ArrowLeft: "back",
  ArrowRight: "forward",
  a: "setA",
  b: "setB",
  "[": "slower",
  "]": "faster",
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

export function listeningKeyOf(event: KeyboardEvent): ListeningKey | null {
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
  return KEYS[event.key.length === 1 ? event.key.toLowerCase() : event.key] ?? null;
}

/**
 * Single-key shortcuts of the audio bar. They act only while the focus is on the page itself:
 * not in a field, not on a control that has its own keys, not with a modifier held.
 */
export function useListeningKeys(enabled: boolean, handler: (key: ListeningKey) => void): void {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(() => {
    if (!enabled) {
      return undefined;
    }
    const onKey = (event: KeyboardEvent) => {
      const key = listeningKeyOf(event);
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
  }, [enabled]);
}
