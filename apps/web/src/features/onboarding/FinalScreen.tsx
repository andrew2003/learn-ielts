import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import type { Profile } from "../../api/profile";

export function FinalScreen({ profile }: { profile: Profile }) {
  const { t } = useTranslation("onboarding");
  const api = useApi();
  const level = useQuery({
    queryKey: ["listening-level"],
    queryFn: () => api.getListeningLevel(),
    retry: false,
  });
  const number = level.data?.level ?? 1;
  return (
    <div className="onboarding-stack">
      {level.isPending ? null : (
        <h2>{t("final.session", { minutes: profile.minutes_per_day, level: number })}</h2>
      )}
      <p>
        <Link to="/listening/learn" className="ui-button ui-button--primary">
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
