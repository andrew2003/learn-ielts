import { useEffect, useRef, useState } from "react";

import { useSettings } from "../../app/settings";
import type { GameChoice } from "../../api/vocabulary";

/** The heading takes the focus when a game appears. */
export function useGameHeading() {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  return heading;
}

/** False without the timer, and for good once the page was hidden during the question. */
export function useCounting(timed: boolean): boolean {
  const [hidden, setHidden] = useState(() => document.visibilityState === "hidden");
  useEffect(() => {
    const watch = () => {
      if (document.visibilityState === "hidden") {
        setHidden(true);
      }
    };
    document.addEventListener("visibilitychange", watch);
    return () => {
      document.removeEventListener("visibilitychange", watch);
    };
  }, []);
  return timed && !hidden;
}

interface GameKeys {
  answered: boolean;
  onNext: () => void;
  /** Number keys pick one of these. */
  choices?: readonly GameChoice[];
  onChoose?: (text: string) => void;
}

export function useGameKeys({ answered, onNext, choices, onChoose }: GameKeys): void {
  const { shortcuts } = useSettings();
  useEffect(() => {
    if (!shortcuts) {
      return undefined;
    }
    const onKey = (event: KeyboardEvent) => {
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (
        event.repeat ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        target?.closest("input, textarea, select, [role=dialog]")
      ) {
        return;
      }
      if (answered) {
        if (event.key === "Enter" && !target?.closest("button, a[href], [role=tab]")) {
          event.preventDefault();
          onNext();
        }
        return;
      }
      const choice = choices?.[Number(event.key) - 1];
      if (choice !== undefined && onChoose !== undefined) {
        event.preventDefault();
        onChoose(choice.text);
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
    };
  }, [shortcuts, answered, onNext, choices, onChoose]);
}
