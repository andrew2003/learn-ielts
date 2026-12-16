import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useSyncExternalStore } from "react";

import { useApi } from "../../api/context";
import type { Me } from "../../api/client";
import { ME_KEY, useSession } from "../../api/session";
import {
  flushOutbox,
  outboxIsVolatile,
  outboxNotices,
  outboxVersion,
  queuedMemories,
  subscribeOutbox,
  waitingCount,
} from "./outbox";
import { vocabKeys } from "./query";

/** The reviews of the signed-in learner that wait to be sent. */
export function useOutbox() {
  const api = useApi();
  const queries = useQueryClient();
  const userId = useSession().data?.id ?? "";
  useSyncExternalStore(subscribeOutbox, outboxVersion);
  const flush = useCallback(async () => {
    if (userId === "") {
      return 0;
    }
    const sent = await flushOutbox(
      userId,
      (items, key) => api.syncReviews(items, key),
      () => queries.getQueryData<Me | null>(ME_KEY)?.id === userId,
    );
    if (sent > 0) {
      await queries.invalidateQueries({ queryKey: vocabKeys.queues });
    }
    return sent;
  }, [api, queries, userId]);
  return {
    userId,
    flush,
    waiting: waitingCount(userId),
    hidden: queuedMemories(userId),
    notices: outboxNotices(userId),
    isVolatile: outboxIsVolatile(userId),
  };
}

export function useFlushOnOnline(flush: () => Promise<unknown>): void {
  useEffect(() => {
    const send = () => {
      void flush();
    };
    window.addEventListener("online", send);
    return () => {
      window.removeEventListener("online", send);
    };
  }, [flush]);
}

/** Sends what waits when a vocabulary page opens and when the connection returns. */
export function useFlushOnOpen(flush: () => Promise<unknown>): void {
  useFlushOnOnline(flush);
  useEffect(() => {
    void flush();
  }, [flush]);
}
