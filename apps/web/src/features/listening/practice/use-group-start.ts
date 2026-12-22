import { useCallback, useRef, useState } from "react";
import { useNavigate } from "react-router";

import { useApi } from "../../../api/context";
import { ApiError, NetworkError } from "../../../api/errors";
import { useSession } from "../../../api/session";
import { uuidv7 } from "../../../api/uuid";
import { describeDevice } from "../../auth/device-info";
import type { PracticeOptions, StartProblem } from "../../library/use-start-exam";
import { writeLease } from "../../room/store/lease";

/** What the step before the room answered: ready, the attempt is not one of these, or try again. */
export type RoomReady = "ok" | "missing" | "failed";

export type GroupStartProblem = StartProblem | { kind: "open"; attemptId: string };

export interface GroupStartOptions {
  /** Runs after the attempt exists and before its room opens; a failure keeps the attempt. */
  beforeRoom?: (attemptId: string) => Promise<RoomReady>;
  /** Keeps the create key across a reload, so the same attempt is answered again. */
  keyStore?: { read: () => string | null; write: (key: string | null) => void };
}

export interface GroupStart {
  starting: boolean;
  problem: GroupStartProblem | null;
  start: (positions: readonly number[], options: PracticeOptions) => Promise<void>;
}

/** Makes one practice attempt of the chosen question groups of a section and opens its room. */
export function useGroupStart(sectionId: string, options: GroupStartOptions = {}): GroupStart {
  const { beforeRoom, keyStore } = options;
  const api = useApi();
  const navigate = useNavigate();
  const session = useSession();
  const userId = session.data?.id;
  const key = useRef<string | null>(null);
  const busy = useRef(false);
  const created = useRef<string | null>(null);
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<GroupStartProblem | null>(null);

  const start = useCallback(
    async (positions: readonly number[], practice: PracticeOptions) => {
      if (busy.current || userId === undefined || positions.length === 0) {
        return;
      }
      busy.current = true;
      setStarting(true);
      setProblem(null);
      const enter = async (attemptId: string): Promise<RoomReady> => {
        const ready = beforeRoom === undefined ? "ok" : await beforeRoom(attemptId);
        if (ready === "ok") {
          created.current = null;
          await navigate(`/practice/${attemptId}`);
        }
        return ready;
      };
      const stay = (problem: GroupStartProblem) => {
        setStarting(false);
        setProblem(problem);
      };
      try {
        if (created.current === null) {
          const sent = key.current ?? keyStore?.read() ?? uuidv7();
          key.current = sent;
          keyStore?.write(sent);
          const attempt = await api.createAttempt(
            {
              mode: "practice",
              target: {
                type: "question_groups",
                id: sectionId,
                positions: [...new Set(positions)].sort((a, b) => a - b),
              },
              options: { device_name: describeDevice(navigator.userAgent).name, ...practice },
            },
            sent,
          );
          key.current = null;
          writeLease(userId, attempt.id, attempt.lease_token);
          created.current = attempt.id;
        }
        if ((await enter(created.current)) !== "ok") {
          stay({ kind: "retry" });
        }
      } catch (error) {
        const again =
          error instanceof NetworkError ||
          (error instanceof ApiError && (error.status >= 500 || error.status === 429));
        if (!again) {
          key.current = null;
          keyStore?.write(null);
        }
        const open = error instanceof ApiError ? error.attemptId : undefined;
        if (open !== undefined && beforeRoom !== undefined) {
          const ready = await enter(open);
          if (ready !== "ok") {
            stay(ready === "missing" ? { kind: "open", attemptId: open } : { kind: "retry" });
          }
          return;
        }
        setStarting(false);
        if (error instanceof ApiError && error.code === "PRACTICE_MODE_NOT_AVAILABLE") {
          setProblem({ kind: "mode" });
        } else if (error instanceof ApiError && error.status === 410) {
          setProblem({ kind: "withdrawn" });
        } else if (error instanceof ApiError && error.status === 404) {
          setProblem({ kind: "missing" });
        } else {
          setProblem({ kind: "retry" });
        }
      } finally {
        busy.current = false;
      }
    },
    [api, beforeRoom, keyStore, navigate, sectionId, userId],
  );

  return { starting, problem, start };
}
