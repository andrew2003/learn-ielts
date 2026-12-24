import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import { unsentCount } from "../room/store/answers";
import { outboxVersion, subscribeOutbox, waitingCount } from "../vocab/outbox";
import { offlineVersion, subscribeOffline } from "./db";
import { readQueue } from "./store";

/**
 * What this device holds, read again whenever it changes. Undefined while the first read for
 * this `key` runs.
 */
export function useStored<T>(key: string, load: () => Promise<T>): T | undefined {
  const version = useSyncExternalStore(subscribeOffline, offlineVersion);
  const sent = useSyncExternalStore(subscribeOutbox, outboxVersion);
  const [state, setState] = useState<{ key: string; value: T } | null>(null);
  const loader = useRef(load);
  loader.current = load;
  useEffect(() => {
    let current = true;
    void loader.current().then(
      (value) => {
        if (current) {
          setState({ key, value });
        }
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [key, version, sent]);
  return state?.key === key ? state.value : undefined;
}

/** Changes and answers of this learner that the server does not have yet. */
export async function waitingOperations(userId: string): Promise<number> {
  const queued = await readQueue(userId);
  const exam = await unsentCount(userId).catch(() => 0);
  return queued.length + waitingCount(userId) + exam;
}

export const useWaiting = (userId: string): number =>
  useStored(userId, () => (userId === "" ? Promise.resolve(0) : waitingOperations(userId))) ?? 0;
