import { Navigate } from "react-router";
import { useTranslation } from "react-i18next";

import { useSession } from "../../api/session";
import { Page } from "../../app/Page";
import { welcomeWasShown } from "../onboarding/flow";
import { useProfile } from "../settings/queries";

export function HomePage() {
  const { t } = useTranslation("app");
  const session = useSession();
  const profile = useProfile();
  const name = session.data?.display_name ?? null;
  const userId = session.data?.id ?? null;
  if (userId !== null && profile.data?.data.onboarding_done === false && !welcomeWasShown(userId)) {
    return <Navigate to="/welcome?step=1" replace />;
  }
  return (
    <Page title={t("menu.home")}>
      <p>{name === null ? t("home.welcomeAnonymous") : t("home.welcome", { name })}</p>
      <p>{t("home.lead")}</p>
    </Page>
  );
}
