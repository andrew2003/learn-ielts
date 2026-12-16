import { PageHeading, Tabs } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, useLocation, useNavigate, useParams } from "react-router";

import { APP_NAME } from "../../app/app-name";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { TodayTab } from "./TodayTab";
import { WordsTab } from "./WordsTab";
import "./vocab.css";

const TABS = ["today", "words"] as const;
type VocabTab = (typeof TABS)[number];

export const VocabularyRedirect = () => <Navigate to="/vocabulary/today" replace />;

export function VocabularyRoute() {
  const { tab } = useParams();
  const known = TABS.find((value) => value === tab);
  return known === undefined ? <NotFoundPage /> : <VocabularyPage key="vocab" tab={known} />;
}

/** The tabs are URLs; after a tab change the focus goes back to the tab list. */
function VocabularyPage({ tab }: { tab: VocabTab }) {
  const { t } = useTranslation("vocab");
  const navigate = useNavigate();
  const location = useLocation();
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
      <Tabs
        label={t("tabs")}
        value={tab}
        onChange={(next) => {
          void navigate(`/vocabulary/${next}`, { state: { fromTab: true } });
        }}
        tabs={TABS.map((value) => ({
          value,
          label: t(`tab.${value}`),
          panel: value !== tab ? null : value === "today" ? <TodayTab /> : <WordsTab />,
        }))}
      />
    </>
  );
}
