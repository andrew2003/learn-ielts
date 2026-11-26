import { OfflineBanner } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Outlet } from "react-router";

import { APP_NAME } from "./app-name";
import { PreferenceSwitches } from "./PreferenceSwitches";
import { useOnlineStatus } from "./useOnlineStatus";

export function AuthLayout() {
  const { t } = useTranslation("app");
  const online = useOnlineStatus();
  return (
    <div className="auth-layout">
      {online ? null : <OfflineBanner>{t("states.offline")}</OfflineBanner>}
      <div className="auth-layout__tools">
        <PreferenceSwitches />
      </div>
      <main id="main" className="auth-layout__main" tabIndex={-1}>
        <p className="shell__brand">{APP_NAME}</p>
        <Outlet />
      </main>
    </div>
  );
}
