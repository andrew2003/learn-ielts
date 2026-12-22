import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";

import { useApi } from "../../api/context";
import type { SaveStudyPlanRequest, StudyPlan } from "../../api/daily";
import { useActionKeys } from "../../api/use-action-keys";
import { DAILY_KEY, hasFieldCode } from "../home/use-daily";
import { useCachedMe } from "../settings/queries";

export const PLAN_KEY = ["study-plan"] as const;

export function useStudyPlan() {
  const api = useApi();
  const me = useCachedMe();
  return useQuery<StudyPlan>({
    queryKey: PLAN_KEY,
    queryFn: () => api.getStudyPlan(),
    enabled: me !== null,
    refetchOnMount: "always",
  });
}

/** A date equal to the exam date is sent as none, so the plan keeps following the exam date. */
export function planBody(
  sessions: number,
  minutes: number,
  date: string | null,
  examDate: string | null,
): SaveStudyPlanRequest {
  return {
    sessions_per_week: sessions,
    minutes,
    target_date: date === "" || date === examDate ? null : date,
  };
}

export function useSaveStudyPlan() {
  const api = useApi();
  const queryClient = useQueryClient();
  const once = useActionKeys();
  return useCallback(
    async (body: SaveStudyPlanRequest): Promise<StudyPlan> => {
      const saved = await once(JSON.stringify(body), (key) => api.saveStudyPlan(body, key));
      queryClient.setQueryData(PLAN_KEY, saved);
      await queryClient.invalidateQueries({ queryKey: PLAN_KEY });
      await queryClient.invalidateQueries({ queryKey: DAILY_KEY });
      return saved;
    },
    [api, once, queryClient],
  );
}

/**
 * For screens that change minutes or sessions and send the saved date back unchanged: once that date
 * has passed the server refuses it, so the change is saved without it.
 */
export function useSaveKeptStudyPlan() {
  const save = useSaveStudyPlan();
  return useCallback(
    async (body: SaveStudyPlanRequest): Promise<StudyPlan> => {
      try {
        return await save(body);
      } catch (error) {
        if (!hasFieldCode(error, "IN_PAST")) {
          throw error;
        }
        return save({ ...body, target_date: null });
      }
    },
    [save],
  );
}
