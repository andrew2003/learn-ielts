import { useQuery } from "@tanstack/react-query";
import { useRef } from "react";

import { useApi } from "../../../api/context";

export const SUGGESTED_KEY = ["listening-suggested"] as const;
const LIMIT = 3;
export const POLL_MS = 15_000;
export const MAX_POLLS = 40;

/** Asks again while a lesson is being written, a bounded number of times. */
export function useSuggested() {
  const api = useApi();
  const calls = useRef(0);
  const query = useQuery({
    queryKey: SUGGESTED_KEY,
    queryFn: async () => {
      calls.current += 1;
      const answer = await api.getListeningSuggested(LIMIT);
      if (!answer.composing) {
        calls.current = 0;
      }
      return answer;
    },
    gcTime: 0,
    retry: false,
    // A failed repeat keeps the last answer, so it does not end the waiting; it counts too.
    refetchInterval: (now) =>
      now.state.data?.composing === true && calls.current <= MAX_POLLS ? POLL_MS : false,
  });
  return {
    query,
    gaveUp: query.data?.composing === true && !query.isFetching && calls.current > MAX_POLLS,
    retry: () => {
      calls.current = 0;
      void query.refetch();
    },
  };
}
