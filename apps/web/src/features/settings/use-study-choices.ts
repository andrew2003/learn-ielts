import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useCallback, useRef, useState } from "react";

import type { StudyPlan } from "../../api/daily";
import type { Profile, Versioned } from "../../api/profile";
import { PLAN_KEY, planBody, useSaveKeptStudyPlan } from "../plan/use-plan";
import { PROFILE_KEY } from "./queries";
import { useSaveProfile } from "./use-save-profile";

export type StudyField = "minutes_per_day" | "days_per_week";
export type StudyOutcome = "saved" | "failed" | "superseded";

interface Choice {
  field: StudyField;
  value: number;
}
type Choices = Record<StudyField, Choice | null>;

const NONE: Choices = { minutes_per_day: null, days_per_week: null };

/** The profile only holds up to one study day for each day of the week. */
const MAX_PROFILE_DAYS = 7;

/**
 * Saves the minutes and sessions one change after another. A plan is saved whole, so each save starts
 * from the plan the one before it left; a choice replaced while it waited is not sent.
 */
export function useStudyChoices() {
  const queryClient = useQueryClient();
  const savePlan = useSaveKeptStudyPlan();
  const saveProfile = useSaveProfile();
  const latest = useRef(NONE);
  const [chosen, setChosen] = useState(NONE);

  const { mutateAsync } = useMutation({
    scope: { id: "study-choices" },
    networkMode: "always",
    mutationFn: async (choice: Choice): Promise<void> => {
      const { field, value } = choice;
      if (latest.current[field] !== choice) {
        return;
      }
      const plan = queryClient.getQueryData<StudyPlan>(PLAN_KEY);
      const profile = queryClient.getQueryData<Versioned<Profile>>(PROFILE_KEY)?.data;
      if (plan === undefined || profile === undefined) {
        throw new Error("the study plan is not loaded");
      }
      const byMinutes = field === "minutes_per_day";
      await savePlan(
        planBody(
          byMinutes ? plan.sessions_per_week : value,
          byMinutes ? value : plan.minutes,
          plan.target_date,
          profile.exam_date,
        ),
      );
      if (byMinutes || value <= MAX_PROFILE_DAYS) {
        await saveProfile({ [field]: value });
      }
    },
  });

  const choose = useCallback(
    async (field: StudyField, value: number): Promise<StudyOutcome> => {
      const choice: Choice = { field, value };
      latest.current = { ...latest.current, [field]: choice };
      setChosen(latest.current);
      const ok = await mutateAsync(choice).then(
        () => true,
        () => false,
      );
      if (latest.current[field] !== choice) {
        return "superseded";
      }
      latest.current = { ...latest.current, [field]: null };
      setChosen(latest.current);
      return ok ? "saved" : "failed";
    },
    [mutateAsync],
  );

  return {
    /** The values on their way to the server, to be shown until the answer is known. */
    minutes: chosen.minutes_per_day?.value,
    days: chosen.days_per_week?.value,
    choose,
  };
}
