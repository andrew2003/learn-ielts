import { useQuery } from "@tanstack/react-query";
import { useRef } from "react";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";

/** How long the page keeps asking while the server grades. Tests shorten it. */
export const RESULT_WAIT = { maxMs: 120_000, defaultSeconds: 5 };

const isGrading = (error: unknown): boolean => error instanceof ApiError && error.status === 503;

export function useResult(attemptId: string) {
  const api = useApi();
  const started = useRef(Date.now());
  return useQuery({
    queryKey: ["attempt-result", attemptId],
    queryFn: () => api.getAttemptResult(attemptId),
    gcTime: 0,
    staleTime: 0,
    refetchOnWindowFocus: false,
    retry: (_count, error) => isGrading(error) && Date.now() - started.current < RESULT_WAIT.maxMs,
    retryDelay: (_count, error) =>
      ((error instanceof ApiError ? error.retryAfterSeconds : undefined) ??
        RESULT_WAIT.defaultSeconds) * 1000,
  });
}

export { isGrading };

/** Whether the exam is still open, so a link back into the room makes sense. */
export function useAttemptOpen(attemptId: string, enabled: boolean) {
  const api = useApi();
  return useQuery({
    queryKey: ["attempt-open", attemptId],
    queryFn: () => api.getAttempt(attemptId),
    enabled,
    gcTime: 0,
    retry: false,
  });
}
