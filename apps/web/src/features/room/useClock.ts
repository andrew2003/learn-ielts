import { useEffect, useRef, useState } from "react";

import { crossedMarks, remainingOf } from "./clock";
import type { ClockBase } from "./clock";

export interface ClockReading {
  /** `null` while the clock does not run. */
  remainingMs: number | null;
  /** A mark just crossed, as seconds left; changes each time one is crossed. */
  announce: { seconds: number; id: number } | null;
}

/** Counts down from the last server figure; ticks once per second. */
export function useClock(base: ClockBase | null, running: boolean): ClockReading {
  const [reading, setReading] = useState<ClockReading>({
    remainingMs: base === null ? null : remainingOf(base),
    announce: null,
  });
  const previous = useRef<number | null>(base === null ? null : remainingOf(base));
  const counter = useRef(0);

  useEffect(() => {
    if (base === null) {
      previous.current = null;
      setReading({ remainingMs: null, announce: null });
      return undefined;
    }
    const read = () => {
      const left = remainingOf(base);
      const last = previous.current;
      previous.current = left;
      const crossed = last === null ? [] : crossedMarks(last, left);
      setReading((old) => {
        const mark = crossed.at(-1);
        if (mark === undefined) {
          return old.remainingMs === left ? old : { ...old, remainingMs: left };
        }
        counter.current += 1;
        return { remainingMs: left, announce: { seconds: mark, id: counter.current } };
      });
    };
    read();
    if (!running) {
      return undefined;
    }
    const timer = setInterval(read, 1000);
    return () => {
      clearInterval(timer);
    };
  }, [base, running]);

  return reading;
}
