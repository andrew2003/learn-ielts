import { useCallback, useEffect, useRef, useState } from "react";

export const POLL_MS = 2000;
export const POLL_LIMIT_MS = 60_000;

function usePageVisible(): boolean {
  const [visible, setVisible] = useState(document.visibilityState !== "hidden");
  useEffect(() => {
    const update = () => {
      setVisible(document.visibilityState !== "hidden");
    };
    document.addEventListener("visibilitychange", update);
    return () => {
      document.removeEventListener("visibilitychange", update);
    };
  }, []);
  return visible;
}

/** Asks again every two seconds while a comment is awaited, for at most a minute of a visible page. */
export function useFeedbackPolling(active: boolean, poll: () => Promise<unknown>) {
  const visible = usePageVisible();
  const [timedOut, setTimedOut] = useState(false);
  const [round, setRound] = useState(0);
  const ticks = useRef(0);
  const busy = useRef(false);
  const latest = useRef(poll);
  useEffect(() => {
    latest.current = poll;
  });

  useEffect(() => {
    if (!active) {
      ticks.current = 0;
      setTimedOut(false);
      return undefined;
    }
    if (!visible || timedOut) {
      return undefined;
    }
    const timer = setInterval(() => {
      ticks.current += 1;
      if (ticks.current * POLL_MS >= POLL_LIMIT_MS) {
        setTimedOut(true);
        return;
      }
      if (busy.current) {
        return;
      }
      busy.current = true;
      void latest
        .current()
        .catch(() => undefined)
        .finally(() => {
          busy.current = false;
        });
    }, POLL_MS);
    return () => {
      clearInterval(timer);
    };
  }, [active, visible, timedOut, round]);

  const retry = useCallback(() => {
    ticks.current = 0;
    setTimedOut(false);
    setRound((now) => now + 1);
  }, []);
  return { timedOut, retry };
}
