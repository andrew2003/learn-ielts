import { Navigate } from "react-router";
import { useTranslation } from "react-i18next";
import { LoadingState } from "@learn-ielts/ui";

import { useSession } from "../../api/session";
import { Page } from "../../app/Page";
import { welcomeWasShown } from "../onboarding/flow";
import { useProfile } from "../settings/queries";
import { ErrorSummary } from "./ErrorSummary";
import { ExamCountdown, Today } from "./Today";
import "./home.css";

export function HomePage() {
  const { t } = useTranslation("app");
  const session = useSession();
  const profile = useProfile();
  const name = session.data?.display_name ?? null;
  const userId = session.data?.id ?? null;
  if (userId !== null && profile.data?.data.onboarding_done === false && !welcomeWasShown(userId)) {
    return <Navigate to="/welcome?step=1" replace />;
  }
  // The first read of a session builds it, so it waits until we know the learner stays here.
  const deciding = profile.isPending && !profile.isPaused;
  return (
    <Page title={t("menu.home")}>
      <p>{name === null ? t("home.welcomeAnonymous") : t("home.welcome", { name })}</p>
      {deciding ? (
        <LoadingState
          label={t("states.loading")}
          retryLabel={t("states.retry")}
          onRetry={() => void profile.refetch()}
        />
      ) : (
        <div className="home-stack">
          <Today />
          <ErrorSummary />
          <ExamCountdown />
        </div>
      )}
    </Page>
  );
}
