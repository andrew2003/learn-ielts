import { OfflineBanner, PageHeading, Tabs } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, useLocation, useNavigate, useParams } from "react-router";

import { APP_NAME } from "../../app/app-name";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { LookupTab } from "./LookupTab";
import { MineTab } from "./MineTab";
import { useDownloadedGrammar } from "./OfflineGrammar";
import { TodayTab } from "./TodayTab";
import { TopicsTab } from "./TopicsTab";
import "./grammar.css";

const TABS = ["today", "topics", "mine", "lookup"] as const;
type GrammarTab = (typeof TABS)[number];

const PANELS = { today: TodayTab, topics: TopicsTab, mine: MineTab, lookup: LookupTab };

export const GrammarRedirect = () => <Navigate to="/grammar/today" replace />;

export function GrammarRoute() {
  const { tab } = useParams();
  const known = TABS.find((value) => value === tab);
  return known === undefined ? <NotFoundPage /> : <GrammarPage key="grammar" tab={known} />;
}

/** The tabs are URLs; after a tab change the focus goes back to the tab list. */
function GrammarPage({ tab }: { tab: GrammarTab }) {
  const Panel = PANELS[tab];
  const { t } = useTranslation("grammar");
  const navigate = useNavigate();
  const location = useLocation();
  const online = useOnlineStatus();
  const downloaded = (useDownloadedGrammar().stored?.topics ?? null) !== null;
  const heading = useRef<HTMLHeadingElement>(null);
  const title = t("title");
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
  return (
    <>
      <PageHeading ref={heading} focusable>
        {title}
      </PageHeading>
      {online ? null : (
        <OfflineBanner>{t(downloaded ? "offlineDownloaded" : "offline")}</OfflineBanner>
      )}
      <div className="grammar-tabs">
        <Tabs
          label={t("tabs")}
          value={tab}
          onChange={(next) => {
            void navigate(`/grammar/${next}`, { state: { fromTab: true } });
          }}
          tabs={TABS.map((value) => ({
            value,
            label: t(`tab.${value}`),
            panel: value !== tab ? null : <Panel />,
          }))}
        />
      </div>
    </>
  );
}
