import type { QueryClient } from "@tanstack/react-query";

/**
 * Queries this device can answer itself run without a network too. The others stay paused, with
 * the offline message of their screen.
 */
const LOCAL = [
  ["me"],
  ["vocab", "queue"],
  ["vocab", "session"],
  ["vocab", "cards"],
  ["vocab", "card"],
  ["grammar", "today"],
  ["grammar", "topics"],
  ["grammar", "lesson"],
  ["grammar", "session"],
  ["error-patterns"],
  ["error-pattern"],
];

export function allowOfflineQueries(queries: QueryClient): void {
  for (const queryKey of LOCAL) {
    queries.setQueryDefaults(queryKey, { networkMode: "always", refetchOnReconnect: true });
  }
}
