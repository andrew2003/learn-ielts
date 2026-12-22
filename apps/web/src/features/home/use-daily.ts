import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useMemo } from "react";

import { useApi } from "../../api/context";
import type { DailyOp, DailyProgress, DailySession } from "../../api/daily";
import { ApiError } from "../../api/errors";
import type { Versioned } from "../../api/profile";
import { useActionKeys } from "../../api/use-action-keys";

export const DAILY_KEY = ["daily-session"] as const;

export function useDailySession(enabled = true) {
  const api = useApi();
  return useQuery<Versioned<DailySession>>({
    queryKey: DAILY_KEY,
    queryFn: () => api.getDailySession(),
    enabled,
    refetchOnWindowFocus: "always",
  });
}

export const hasFieldCode = (error: unknown, code: string): boolean =>
  error instanceof ApiError && error.errors.some((item) => item.code === code);

/** Every write answers the whole session and its new ETag, which replace what is held. */
export function useDailyWrites() {
  const api = useApi();
  const queryClient = useQueryClient();
  const once = useActionKeys();

  const apply = useCallback(
    async (action: string, send: (key: string) => Promise<Versioned<DailySession>>) => {
      try {
        const answer = await once(action, send);
        await queryClient.cancelQueries({ queryKey: DAILY_KEY });
        queryClient.setQueryData(DAILY_KEY, answer);
        return answer.data;
      } catch (error) {
        if (error instanceof ApiError && (error.status === 404 || error.status === 412)) {
          await queryClient.invalidateQueries({ queryKey: DAILY_KEY });
        }
        throw error;
      }
    },
    [once, queryClient],
  );

  return useMemo(
    () => ({
      progress: (itemId: string, state: DailyProgress["state"]) =>
        apply(`${itemId}:${state}`, (key) => api.saveDailyItemProgress(itemId, { state }, key)),
      patch: (ops: DailyOp[]) => {
        const etag = queryClient.getQueryData<Versioned<DailySession>>(DAILY_KEY)?.etag ?? "";
        return apply(`${etag}:${JSON.stringify(ops)}`, (key) =>
          api.updateDailySession(ops, etag, key),
        );
      },
      rebuild: (minutes: number) =>
        apply(`rebuild:${String(minutes)}`, (key) => api.rebuildDailySession(minutes, key)),
    }),
    [api, apply, queryClient],
  );
}
