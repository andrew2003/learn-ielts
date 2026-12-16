import { useQuery } from "@tanstack/react-query";

import { useApi } from "../../../api/context";
import type { StatsMode, StatsRange } from "../../../api/learning";

export function useStats(range: StatsRange, mode: StatsMode) {
  const api = useApi();
  return useQuery({
    queryKey: ["error-stats", range, mode],
    queryFn: () => api.getErrorStats(range, mode),
    staleTime: 30_000,
  });
}
