import { Badge, Icon, OfflineBanner } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link, NavLink, Outlet, useLocation } from "react-router";
import type { MouseEvent } from "react";

import { RunBar } from "../features/home/RunBar";
import { AddWordButton } from "../features/vocab/AddWordButton";
import { AccountSettingsSync } from "./AccountSettingsSync";
import { APP_NAME } from "./app-name";
import { DESKTOP_MENU, PHONE_BAR } from "./nav-config";
import type { NavItem } from "./nav-config";
import { PreferenceSwitches } from "./PreferenceSwitches";
import { RouteErrorBoundary } from "./RouteErrorBoundary";
import { useOnlineStatus } from "./useOnlineStatus";

function NavEntry({ entry, showSoon }: { entry: NavItem; showSoon: boolean }) {
  const { t } = useTranslation("app");
  return (
    <li>
      <NavLink to={entry.path} end={entry.path === "/"} className="shell-link">
        <Icon name={entry.icon} />
        <span className="shell-link__label">{t(entry.labelKey)}</span>
        {showSoon && entry.status === "soon" ? <Badge>{t("soon.badge")}</Badge> : null}
      </NavLink>
    </li>
  );
}

export function AppShell() {
  const { t } = useTranslation("app");
  const online = useOnlineStatus();
  const location = useLocation();

  const skip = (event: MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault();
    document.getElementById("main")?.focus();
  };

  return (
    <div className="shell">
      <AccountSettingsSync />
      <a className="shell__skip" href="#main" onClick={skip}>
        {t("skip")}
      </a>
      {online ? null : <OfflineBanner>{t("states.offline")}</OfflineBanner>}
      <header className="shell__header">
        <span className="shell__brand">{APP_NAME}</span>
        <div className="shell__tools">
          <PreferenceSwitches />
          <AddWordButton />
          <Link to="/account" className="shell-link shell__account">
            <Icon name="account" />
            <span className="shell-link__label">{t("menu.account")}</span>
          </Link>
        </div>
      </header>
      <nav className="shell__menu" aria-label={t("nav.main")}>
        <ul>
          {DESKTOP_MENU.map((entry) => (
            <NavEntry key={entry.path} entry={entry} showSoon />
          ))}
        </ul>
      </nav>
      <main id="main" className="shell__main" tabIndex={-1}>
        <RouteErrorBoundary key={location.pathname}>
          <Outlet />
        </RouteErrorBoundary>
        <RunBar />
      </main>
      <nav className="shell__bar" aria-label={t("nav.bottom")}>
        <ul>
          {PHONE_BAR.map((entry) => (
            <NavEntry key={entry.path} entry={entry} showSoon={false} />
          ))}
        </ul>
      </nav>
    </div>
  );
}
