import { useEffect } from "react";

interface WakeLockLike {
  release: () => Promise<void>;
}
interface WakeLockApi {
  request: (type: "screen") => Promise<WakeLockLike>;
}

/** Asks the browser to keep the screen on while `active`; every failure is ignored. */
export function useWakeLock(active: boolean): void {
  useEffect(() => {
    if (!active) {
      return undefined;
    }
    let sentinel: WakeLockLike | null = null;
    let stopped = false;
    const request = async () => {
      const api = (navigator as { wakeLock?: WakeLockApi }).wakeLock;
      if (api === undefined || stopped) {
        return;
      }
      try {
        sentinel = await api.request("screen");
      } catch {
        sentinel = null;
      }
    };
    const onVisible = () => {
      if (document.visibilityState === "visible") {
        void request();
      }
    };
    void request();
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      stopped = true;
      document.removeEventListener("visibilitychange", onVisible);
      void sentinel?.release().catch(() => undefined);
    };
  }, [active]);
}
