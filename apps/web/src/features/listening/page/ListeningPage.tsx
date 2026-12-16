import type { ReactNode } from "react";
import { PageHeading, Tabs } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate, useParams, useSearchParams } from "react-router";

import { APP_NAME } from "../../../app/app-name";
import { NotFoundPage } from "../../coming-soon/NotFoundPage";
import { NO_FILTERS, readFilters } from "../practice/filters";
import { ExamTab, HistoryTab, LearnTab, PracticeTab } from "./tabs";
import { useListeningSections } from "./use-listening-sections";
import "./listening-page.css";

export const LISTENING_TABS = ["learn", "practice", "exam", "history"] as const;
export type ListeningTab = (typeof LISTENING_TABS)[number];

export const tabPath = (tab: ListeningTab): string => `/listening/${tab}`;

export function ListeningRoute() {
  const { tab } = useParams();
  const known = LISTENING_TABS.find((value) => value === tab);
  return known === undefined ? <NotFoundPage /> : <ListeningPage tab={known} />;
}

/** The four tabs are four URLs; after a tab change the focus goes back to the tab list. */
export function ListeningPage({ tab }: { tab: ListeningTab }) {
  const { t } = useTranslation("listening");
  const { t: app } = useTranslation("app");
  const navigate = useNavigate();
  const location = useLocation();
  const heading = useRef<HTMLHeadingElement>(null);
  const title = app("menu.listening");
  useEffect(() => {
    document.title = `${title} \u00B7 ${APP_NAME}`;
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
  const [params] = useSearchParams();
  const data = useListeningSections(tab === "practice" ? readFilters(params) : NO_FILTERS);
  const panels: Record<ListeningTab, ReactNode> = {
    learn: <LearnTab data={data} />,
    practice: <PracticeTab data={data} />,
    exam: <ExamTab data={data} />,
    history: <HistoryTab />,
  };
  return (
    <>
      <PageHeading ref={heading} focusable>
        {title}
      </PageHeading>
      <Tabs
        label={t("page.tabs")}
        value={tab}
        onChange={(next) => {
          void navigate(tabPath(next), { state: { fromTab: true } });
        }}
        tabs={LISTENING_TABS.map((value) => ({
          value,
          label: t(`page.tab.${value}`),
          panel: value === tab ? panels[value] : null,
        }))}
      />
    </>
  );
}
