import { useQuery } from "@tanstack/react-query";

import { useApi } from "../../api/context";
import { useAccountSettings } from "../settings/queries";

export const queueKey = (attemptId: string) => ["diagnosis-queue", attemptId] as const;

/** The queue holds as many wrong questions as the account setting allows. */
export function useDiagnosisQueue(attemptId: string) {
  const api = useApi();
  const settings = useAccountSettings();
  const limit = settings.data?.data.diagnose_limit;
  return useQuery({
    queryKey: queueKey(attemptId),
    queryFn: () => api.listDiagnosisQueue(attemptId, limit),
    enabled: !settings.isPending,
    gcTime: 0,
    staleTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
}
