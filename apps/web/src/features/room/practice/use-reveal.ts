import { useCallback, useRef, useState } from "react";

import { ApiError, NetworkError } from "../../../api/errors";
import { uuidv7 } from "../../../api/uuid";
import type { PracticeCalls, RevealRequest, RevealedQuestion } from "../../../api/practice";

export type RevealScope = RevealRequest["scope"];
export type RevealProblem = "offline" | "retry" | "failed" | null;

export interface RevealHandle {
  /** Every question the server revealed in this attempt, by question id. */
  revealed: Record<string, RevealedQuestion>;
  /** The scope of the call that is in flight, as `question:3` or `group:1`. */
  busy: string | null;
  problem: RevealProblem;
  reveal: (scope: RevealScope) => Promise<void>;
  /** Questions whose answer the server froze. */
  frozen: ReadonlySet<string>;
  adopt: (items: readonly RevealedQuestion[]) => void;
}

export interface RevealHost {
  api: Pick<PracticeCalls, "revealAttemptAnswers">;
  attemptId: string;
  token: () => string | null;
  online: boolean;
  /** Sends the answers still on the device before the server grades them. */
  flush: () => Promise<void>;
  onLeaseLost: () => void;
  onClosed: () => void;
}

export const scopeKey = (scope: RevealScope): string =>
  scope.type === "question"
    ? `question:${String(scope.number)}`
    : scope.type === "group"
      ? `group:${String(scope.position)}`
      : "all";

/** Asks the server for right and wrong; a retry of the same press keeps its key. */
export function useReveal(host: RevealHost): RevealHandle {
  const [revealed, setRevealed] = useState<Record<string, RevealedQuestion>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [problem, setProblem] = useState<RevealProblem>(null);
  const keys = useRef(new Map<string, string>());
  const hostRef = useRef(host);
  hostRef.current = host;
  const working = useRef(false);

  const adopt = useCallback((items: readonly RevealedQuestion[]) => {
    setRevealed((old) => {
      const next = { ...old };
      for (const item of items) {
        next[item.question_id] = item;
      }
      return next;
    });
  }, []);

  const reveal = useCallback(
    async (scope: RevealScope) => {
      const current = hostRef.current;
      const token = current.token();
      if (working.current || token === null) {
        return;
      }
      if (!current.online) {
        setProblem("offline");
        return;
      }
      working.current = true;
      const name = scopeKey(scope);
      setBusy(name);
      setProblem(null);
      const key = keys.current.get(name) ?? uuidv7();
      keys.current.set(name, key);
      try {
        await current.flush();
        const result = await current.api.revealAttemptAnswers(
          current.attemptId,
          { lease_token: token, scope },
          key,
        );
        keys.current.delete(name);
        adopt(result.revealed);
      } catch (error) {
        if (error instanceof ApiError && error.status === 409) {
          if (error.code === "ATTEMPT_LEASE_LOST") {
            current.onLeaseLost();
          } else if (error.code === "ALREADY_SUBMITTED") {
            current.onClosed();
          }
          keys.current.delete(name);
          return;
        }
        if (error instanceof NetworkError) {
          setProblem("offline");
        } else if (error instanceof ApiError && (error.status >= 500 || error.status === 429)) {
          setProblem("retry");
        } else {
          keys.current.delete(name);
          setProblem("failed");
        }
      } finally {
        working.current = false;
        setBusy(null);
      }
    },
    [adopt],
  );

  const frozen = new Set(
    Object.values(revealed)
      .filter((item) => item.answered)
      .map((item) => item.question_id),
  );
  return { revealed, busy, problem, reveal, frozen, adopt };
}
