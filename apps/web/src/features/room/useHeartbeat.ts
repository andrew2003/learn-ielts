import { useEffect, useRef } from "react";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { HeartbeatResult } from "../../api/practice";
import { takeEventSeq } from "./store/meta";

export const HEARTBEAT_MS = 10_000;

export interface HeartbeatOptions {
  attemptId: string;
  userId: string;
  active: boolean;
  token: string | null;
  audioPos: () => number | undefined;
  now: () => number;
  onReply: (reply: HeartbeatResult) => void;
  onLeaseLost: () => void;
  onClosed: () => void;
}

/** A beat every 10 seconds, at once when the tab shows again or the network returns. */
export function useHeartbeat(options: HeartbeatOptions): void {
  const api = useApi();
  const latest = useRef(options);
  latest.current = options;
  const { active, token, attemptId } = options;

  useEffect(() => {
    if (!active || token === null) {
      return undefined;
    }
    const beat = async () => {
      const current = latest.current;
      const position = current.audioPos();
      try {
        const reply = await api.sendAttemptHeartbeat(attemptId, {
          lease_token: token,
          ...(position === undefined ? {} : { audio_pos_ms: Math.round(position) }),
        });
        current.onReply(reply);
      } catch (error) {
        if (error instanceof ApiError && error.status === 409) {
          if (error.code === "ATTEMPT_LEASE_LOST") {
            current.onLeaseLost();
            return;
          }
          if (error.code === "ALREADY_SUBMITTED") {
            current.onClosed();
            return;
          }
        }
        /* Any other failure is ignored: typing never stops because of a beat. */
      }
    };
    const tabEvent = async (type: "tab_hidden" | "tab_visible") => {
      const current = latest.current;
      try {
        const seq = await takeEventSeq(current.userId, attemptId);
        await api.postAttemptEvent(attemptId, {
          lease_token: token,
          type,
          client_ts: new Date(current.now()).toISOString(),
          seq,
        });
      } catch {
        /* A missed tab event is harmless. */
      }
    };
    const timer = setInterval(() => {
      void beat();
    }, HEARTBEAT_MS);
    const onVisibility = () => {
      if (document.visibilityState === "visible") {
        void tabEvent("tab_visible").then(beat);
      } else {
        void tabEvent("tab_hidden");
      }
    };
    const onOnline = () => {
      void beat();
    };
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("online", onOnline);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("online", onOnline);
    };
  }, [api, active, token, attemptId]);
}
