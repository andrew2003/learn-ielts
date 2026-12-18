import { useEffect, useRef } from "react";

const FIELDS = "input, textarea, select, [contenteditable]";
const OWN_KEYS =
  "button, a[href], summary, [role=button], [role=tab], [role=menuitem], [role=checkbox], [role=switch], [role=link]";

/** A key reaches a shortcut only from the page itself, never from a field or a control. */
export function freeTarget(event: KeyboardEvent): boolean {
  const target = event.target;
  if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) {
    return false;
  }
  if (!(target instanceof HTMLElement)) {
    return true;
  }
  return !target.matches(FIELDS) && target.closest(OWN_KEYS) === null;
}

/** Number keys 1 to 9 while shortcuts are on and no field has focus. */
export function useNumberKeys(
  enabled: boolean,
  count: number,
  onKey: (index: number) => void,
  onEnter?: () => void,
) {
  const latest = useRef(onKey);
  const enter = useRef(onEnter);
  useEffect(() => {
    latest.current = onKey;
    enter.current = onEnter;
  });
  useEffect(() => {
    if (!enabled) {
      return undefined;
    }
    const handle = (event: KeyboardEvent) => {
      if (!freeTarget(event)) {
        return;
      }
      if (event.key === "Enter" && enter.current !== undefined) {
        event.preventDefault();
        enter.current();
        return;
      }
      if (!/^[1-9]$/.test(event.key)) {
        return;
      }
      const index = Number(event.key) - 1;
      if (index < count) {
        event.preventDefault();
        latest.current(index);
      }
    };
    document.addEventListener("keydown", handle);
    return () => {
      document.removeEventListener("keydown", handle);
    };
  }, [enabled, count]);
}
