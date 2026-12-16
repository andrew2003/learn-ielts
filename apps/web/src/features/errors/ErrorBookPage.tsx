import { OfflineBanner, PageHeading, Tabs } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, useLocation, useNavigate, useParams } from "react-router";

import { APP_NAME } from "../../app/app-name";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { ERROR_TABS, tabPath } from "./paths";
import type { ErrorTab } from "./paths";
import { AllTab, FixedTab, ToFixTab } from "./tabs";
import { TrendsTab } from "./trends/TrendsTab";
import "./errors.css";

export const ErrorBookRedirect = () => <Navigate to={tabPath("to-fix")} replace />;

export function ErrorBookRoute() {
  const { tab } = useParams();
  const known = ERROR_TABS.find((value) => value === tab);
  return known === undefined ? <NotFoundPage /> : <ErrorBookPage tab={known} />;
}

/** The four tabs are four URLs; after a tab change the focus goes back to the tab list. */
export function ErrorBookPage({ tab }: { tab: ErrorTab }) {
  const { t } = useTranslation("errors");
  const { t: app } = useTranslation("app");
  const navigate = useNavigate();
  const location = useLocation();
  const online = useOnlineStatus();
  const heading = useRef<HTMLHeadingElement>(null);
  const title = app("menu.errorBook");
  useEffect(() => {
    document.title = `${title} · ${APP_NAME}`;
  }, [title]);
  const arrived = useRef({
    page: location.key !== "default",
    fromTab: (location.state as { fromTab?: boolean } | null)?.fromTab === true,
  });
  useEffect(() => {
    if (arrived.current.fromTab) {
      document.querySelector<HTMLElement>("[role=tab][aria-selected=true]")?.focus();
    } else if (arrived.current.page) {
      heading.current?.focus();
    }
  }, []);
  const panels: Record<ErrorTab, ReactNode> = {
    "to-fix": <ToFixTab offline={!online} />,
    all: <AllTab offline={!online} />,
    trends: <TrendsTab />,
    fixed: <FixedTab offline={!online} />,
  };
  return (
    <>
      <PageHeading ref={heading} focusable>
        {title}
      </PageHeading>
      {online ? null : <OfflineBanner>{t("offline")}</OfflineBanner>}
      <Tabs
        label={t("tabs")}
        value={tab}
        onChange={(next) => {
          void navigate(tabPath(next), { state: { fromTab: true } });
        }}
        tabs={ERROR_TABS.map((value) => ({
          value,
          label: t(`tab.${value}`),
          panel: value === tab ? panels[value] : null,
        }))}
      />
    </>
  );
}
