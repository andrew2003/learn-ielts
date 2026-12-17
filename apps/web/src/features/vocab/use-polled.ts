import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { QueryKey } from "@tanstack/react-query";

export const POLL_MS = 3000;
export const MAX_POLLS = 20;

interface Polled<T> {
  queryKey: QueryKey;
  queryFn: () => Promise<T>;
  /** Whether the server is still working on the answer. */
  pending: (data: T) => boolean;
  enabled?: boolean;
}

/** Reads again every few seconds while the server is working, at most `MAX_POLLS` times. */
export function usePolled<T>({ queryKey, queryFn, pending, enabled = true }: Polled<T>) {
  const queries = useQueryClient();
  const query = useQuery({
    queryKey,
    queryFn,
    enabled,
    gcTime: 0,
    refetchInterval: ({ state }) =>
      state.data !== undefined &&
      pending(state.data) &&
      state.dataUpdateCount + state.errorUpdateCount <= MAX_POLLS
        ? POLL_MS
        : false,
  });
  // Read so that every answer renders again, also one that changes nothing.
  const answeredAt = Math.max(query.dataUpdatedAt, query.errorUpdatedAt);
  const state = queries.getQueryState(queryKey);
  const reads = (state?.dataUpdateCount ?? 0) + (state?.errorUpdateCount ?? 0);
  const waiting = query.data !== undefined && pending(query.data);
  return { query, gaveUp: answeredAt > 0 && waiting && reads > MAX_POLLS };
}
