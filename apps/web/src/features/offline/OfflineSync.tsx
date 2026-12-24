import { skipToken, useQuery, useQueryClient } from "@tanstack/react-query";
import type { QueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

import { useApi } from "../../api/context";
import type { Me } from "../../api/client";
import { ME_KEY } from "../../api/session";
import { readOutbox } from "../vocab/outbox";
import { vocabKeys } from "../vocab/query";
import { readPack, readQueue } from "./store";
import { syncNow } from "./sync";

/** Reads again what a send may have changed. A running review is left alone. */
export async function refreshAfterSync(queries: QueryClient): Promise<void> {
  for (const queryKey of [vocabKeys.queues, vocabKeys.cards, ["vocab", "card"]]) {
    await queries.invalidateQueries({ queryKey });
  }
}

/**
 * Sends what waits when the app opens and when the connection returns, and brings the downloaded
 * copy up to date. Reviews alone are sent by the vocabulary pages when they open.
 */
export function OfflineSync() {
  const api = useApi();
  const queries = useQueryClient();
  const userId = useQuery<Me | null>({ queryKey: ME_KEY, queryFn: skipToken }).data?.id ?? null;

  useEffect(() => {
    if (userId === null) {
      return undefined;
    }
    const current = () => queries.getQueryData<Me | null>(ME_KEY)?.id === userId;
    const run = async (reconnected: boolean) => {
      const reviews = reconnected ? readOutbox(userId).length : 0;
      const waiting = (await readQueue(userId)).length + reviews;
      if (waiting === 0 && (await readPack(userId)) === null) {
        return;
      }
      await syncNow(api, userId, current);
      if (waiting > 0 && current()) {
        await refreshAfterSync(queries);
      }
    };
    const reconnect = () => {
      void run(true);
    };
    void run(false);
    window.addEventListener("online", reconnect);
    return () => {
      window.removeEventListener("online", reconnect);
    };
  }, [api, queries, userId]);

  return null;
}
