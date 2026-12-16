import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useRef, useState } from "react";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";

export type StatusProblem = "changed" | "retry";

/** Marks a pattern fixed or reopens it, one call at a time per pattern and status. */
export function useStatusChange(onDone?: () => void) {
  const api = useApi();
  const client = useQueryClient();
  const keys = useRef(new Map<string, string>());
  const busy = useRef(new Set<string>());
  const [pending, setPending] = useState<string[]>([]);
  const [problem, setProblem] = useState<{ id: string; kind: StatusProblem } | null>(null);

  const run = useCallback(
    async (patternId: string, status: "fixed" | "reopen") => {
      const slot = `${patternId}:${status}`;
      if (busy.current.has(patternId)) {
        return;
      }
      busy.current.add(patternId);
      setPending((list) => [...list, patternId]);
      setProblem(null);
      const key = keys.current.get(slot) ?? uuidv7();
      keys.current.set(slot, key);
      try {
        await api.setErrorPatternStatus(patternId, status, key);
        keys.current.delete(slot);
        await client.invalidateQueries({ queryKey: ["error-patterns"] });
        await client.invalidateQueries({ queryKey: ["error-pattern"] });
        onDone?.();
      } catch (error) {
        if (error instanceof ApiError && error.status === 409) {
          keys.current.delete(slot);
          setProblem({ id: patternId, kind: "changed" });
          await client.invalidateQueries({ queryKey: ["error-patterns"] });
        } else {
          setProblem({ id: patternId, kind: "retry" });
        }
      } finally {
        busy.current.delete(patternId);
        setPending((list) => list.filter((id) => id !== patternId));
      }
    },
    [api, client, onDone],
  );
  return { run, pending, problem };
}
