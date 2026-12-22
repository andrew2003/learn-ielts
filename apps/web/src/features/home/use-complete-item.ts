import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useRef } from "react";

import { useApi } from "../../api/context";
import type { DailyItemKind } from "../../api/daily";
import { useCachedMe } from "../settings/queries";
import { readRun } from "./run-store";
import { DAILY_KEY, useDailyWrites } from "./use-daily";

export interface Finished {
  kind: DailyItemKind;
  topicCode?: string;
}

/** Marks the running item done when its own screen reaches the end. Outside a run it does nothing. */
export function useCompleteDailyItem() {
  const api = useApi();
  const queryClient = useQueryClient();
  const userId = useCachedMe()?.id ?? null;
  const { progress } = useDailyWrites();
  const sent = useRef(new Set<string>());

  return useCallback(
    async ({ kind, topicCode }: Finished): Promise<void> => {
      const run = userId === null ? null : readRun(userId);
      if (run === null) {
        return;
      }
      try {
        const { data } = await queryClient.query({
          queryKey: DAILY_KEY,
          queryFn: () => api.getDailySession(),
          staleTime: 0,
        });
        const item = data.items.find(
          (entry) =>
            entry.state === "in_progress" &&
            entry.kind === kind &&
            (topicCode === undefined || entry.target.topic_code === topicCode),
        );
        if (data.date !== run || item === undefined || sent.current.has(item.item_id)) {
          return;
        }
        sent.current.add(item.item_id);
        await progress(item.item_id, "done").catch(() => {
          sent.current.delete(item.item_id);
        });
      } catch {
        // The bar still offers "Done, next".
      }
    },
    [api, progress, queryClient, userId],
  );
}
