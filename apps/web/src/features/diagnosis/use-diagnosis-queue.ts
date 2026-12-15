import { useQuery } from "@tanstack/react-query";

import { useApi } from "../../api/context";

export const queueKey = (attemptId: string) => ["diagnosis-queue", attemptId] as const;

export function useDiagnosisQueue(attemptId: string) {
  const api = useApi();
  return useQuery({
    queryKey: queueKey(attemptId),
    queryFn: () => api.listDiagnosisQueue(attemptId),
    gcTime: 0,
    staleTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
}
