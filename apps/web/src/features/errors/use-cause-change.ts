import { useCallback, useRef, useState } from "react";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { ErrorInstance } from "../../api/learning";
import { uuidv7 } from "../../api/uuid";

export type CauseProblem = "invalid" | "retry";

/** Changes the cause of one error; the key stays until the call works, so a retry counts once. */
export function useCauseChange() {
  const api = useApi();
  const keys = useRef(new Map<string, string>());
  const busy = useRef(new Set<string>());
  const [saved, setSaved] = useState<Record<string, ErrorInstance>>({});
  const [pending, setPending] = useState<string[]>([]);
  const [problems, setProblems] = useState<Record<string, CauseProblem>>({});

  const run = useCallback(
    async (errorId: string, cause: string) => {
      if (busy.current.has(errorId)) {
        return;
      }
      busy.current.add(errorId);
      setPending((list) => [...list, errorId]);
      setProblems((current) =>
        Object.fromEntries(Object.entries(current).filter(([id]) => id !== errorId)),
      );
      const slot = `${errorId}:${cause}`;
      const key = keys.current.get(slot) ?? uuidv7();
      keys.current.set(slot, key);
      try {
        const row = await api.updateError(errorId, { cause }, key);
        keys.current.delete(slot);
        setSaved((current) => ({ ...current, [errorId]: row }));
      } catch (error) {
        const invalid = error instanceof ApiError && error.status === 422;
        if (invalid) {
          keys.current.delete(slot);
        }
        setProblems((current) => ({ ...current, [errorId]: invalid ? "invalid" : "retry" }));
      } finally {
        busy.current.delete(errorId);
        setPending((list) => list.filter((id) => id !== errorId));
      }
    },
    [api],
  );
  return { run, saved, pending, problems };
}
