import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import type { Profile } from "../../api/profile";
import { QueryError } from "../../app/QueryError";
import { PlanEditor } from "../plan/PlanEditor";
import { useStudyPlan } from "../plan/use-plan";

export function FinalScreen({ profile }: { profile: Profile }) {
  const { t } = useTranslation("onboarding");
  const api = useApi();
  const plan = useStudyPlan();
  const level = useQuery({
    queryKey: ["listening-level"],
    queryFn: () => api.getListeningLevel(),
    retry: false,
  });
  const number = level.data?.level ?? 1;
  // A cached plan can be older than what the earlier steps saved, and the form keeps what it gets.
  const fresh = plan.isFetchedAfterMount || plan.isPaused;
  return (
    <div className="onboarding-stack">
      {level.isPending || !fresh ? null : (
        <h2>
          {t("final.session", {
            minutes: plan.data?.minutes ?? profile.minutes_per_day,
            level: number,
          })}
        </h2>
      )}
      {!fresh ? null : plan.data !== undefined ? (
        <PlanEditor plan={plan.data} examDate={profile.exam_date} />
      ) : plan.isError ? (
        <QueryError error={plan.error} onRetry={() => void plan.refetch()} />
      ) : null}
      <p>
        <Link to="/" className="ui-button ui-button--primary">
          {t("final.start")}
        </Link>
      </p>
      <p>{t("final.settings")}</p>
      <p>
        <Link to="/" className="ui-button ui-button--secondary">
          {t("final.home")}
        </Link>
      </p>
    </div>
  );
}
