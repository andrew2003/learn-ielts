import { useQuery } from "@tanstack/react-query";

import { useApi } from "../../api/context";

/** The newest error of a pattern: one small call per visible card. */
export function usePatternExample(patternId: string) {
  const api = useApi();
  return useQuery({
    queryKey: ["error-pattern-example", patternId],
    queryFn: () => api.getErrorPattern(patternId, null, 1),
    staleTime: 60_000,
    select: (data) => data.items[0] ?? null,
  });
}
