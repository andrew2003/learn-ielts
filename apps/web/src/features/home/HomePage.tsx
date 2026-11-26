import { useTranslation } from "react-i18next";

import { useSession } from "../../api/session";
import { Page } from "../../app/Page";

export function HomePage() {
  const { t } = useTranslation("app");
  const session = useSession();
  const name = session.data?.display_name ?? null;
  return (
    <Page title={t("menu.home")}>
      <p>{name === null ? t("home.welcomeAnonymous") : t("home.welcome", { name })}</p>
      <p>{t("home.lead")}</p>
    </Page>
  );
}
