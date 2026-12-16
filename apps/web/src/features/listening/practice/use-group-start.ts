import { useCallback, useRef, useState } from "react";
import { useNavigate } from "react-router";

import { useApi } from "../../../api/context";
import { ApiError, NetworkError } from "../../../api/errors";
import { useSession } from "../../../api/session";
import { uuidv7 } from "../../../api/uuid";
import { describeDevice } from "../../auth/device-info";
import type { PracticeOptions, StartProblem } from "../../library/use-start-exam";
import { writeLease } from "../../room/store/lease";

export interface GroupStart {
  starting: boolean;
  problem: StartProblem | null;
  start: (positions: readonly number[], options: PracticeOptions) => Promise<void>;
}

/** Makes one practice attempt of the chosen question groups of a section and opens its room. */
export function useGroupStart(sectionId: string): GroupStart {
  const api = useApi();
  const navigate = useNavigate();
  const session = useSession();
  const userId = session.data?.id;
  const key = useRef<string | null>(null);
  const busy = useRef(false);
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<StartProblem | null>(null);

  const start = useCallback(
    async (positions: readonly number[], options: PracticeOptions) => {
      if (busy.current || userId === undefined || positions.length === 0) {
        return;
      }
      busy.current = true;
      setStarting(true);
      setProblem(null);
      const sent = key.current ?? uuidv7();
      key.current = sent;
      try {
        const attempt = await api.createAttempt(
          {
            mode: "practice",
            target: {
              type: "question_groups",
              id: sectionId,
              positions: [...new Set(positions)].sort((a, b) => a - b),
            },
            options: { device_name: describeDevice(navigator.userAgent).name, ...options },
          },
          sent,
        );
        key.current = null;
        writeLease(userId, attempt.id, attempt.lease_token);
        await navigate(`/practice/${attempt.id}`);
      } catch (error) {
        const again =
          error instanceof NetworkError ||
          (error instanceof ApiError && (error.status >= 500 || error.status === 429));
        if (!again) {
          key.current = null;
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
    [api, navigate, sectionId, userId],
  );

  return { starting, problem, start };
}
