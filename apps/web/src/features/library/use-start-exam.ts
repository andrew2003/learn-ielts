import { useCallback, useRef, useState } from "react";
import { useNavigate } from "react-router";

import { useApi } from "../../api/context";
import { ApiError, NetworkError } from "../../api/errors";
import { useSession } from "../../api/session";
import { uuidv7 } from "../../api/uuid";
import { describeDevice } from "../auth/device-info";
import { writeLease } from "../room/store/lease";

export type StartProblem =
  | { kind: "reasons"; codes: string[] }
  | { kind: "withdrawn" }
  | { kind: "missing" }
  | { kind: "mode" }
  | { kind: "retry" };

export interface PracticeOptions {
  timer_ms?: number;
  reveal: "after_group" | "after_question" | "at_end";
}

export interface StartExam {
  starting: boolean;
  problem: StartProblem | null;
  start: (practice?: PracticeOptions) => Promise<void>;
}

/** Makes the exam attempt of a section and opens its room. */
export function useStartExam(sectionId: string): StartExam {
  const api = useApi();
  const navigate = useNavigate();
  const session = useSession();
  const userId = session.data?.id;
  const key = useRef<string | null>(null);
  const busy = useRef(false);
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<StartProblem | null>(null);

  const start = useCallback(
    async (practice?: PracticeOptions) => {
      if (busy.current || userId === undefined) {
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
            mode: practice === undefined ? "exam" : "practice",
            target: { type: "section", id: sectionId },
            options: {
              device_name: describeDevice(navigator.userAgent).name,
              ...(practice === undefined ? {} : practice),
            },
          },
          sent,
        );
        key.current = null;
        writeLease(userId, attempt.id, attempt.lease_token);
        await navigate(`${practice === undefined ? "/exam" : "/practice"}/${attempt.id}`);
      } catch (error) {
        if (
          practice === undefined &&
          error instanceof ApiError &&
          error.status === 409 &&
          error.attemptId !== undefined
        ) {
          key.current = null;
          await navigate(`/exam/${error.attemptId}`);
          return;
        }
        const again =
          error instanceof NetworkError ||
          (error instanceof ApiError && (error.status >= 500 || error.status === 429));
        if (!again) {
          key.current = null;
        }
        setStarting(false);
        if (
          error instanceof ApiError &&
          error.status === 422 &&
          error.code === "EXAM_NOT_ALLOWED"
        ) {
          setProblem({ kind: "reasons", codes: error.errors.map((item) => item.code) });
        } else if (error instanceof ApiError && error.code === "PRACTICE_MODE_NOT_AVAILABLE") {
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
