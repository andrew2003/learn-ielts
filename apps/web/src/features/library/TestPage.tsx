import { Badge, EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { ExamStart } from "./ExamStart";
import { PracticeStart } from "./PracticeStart";
import { TestBadges, useBadgeTexts } from "./TestRow";

export function TestPage() {
  const { t } = useTranslation("library");
  const { testId = "" } = useParams();
  const api = useApi();
  const text = useBadgeTexts();
  const test = useQuery({ queryKey: ["test", testId], queryFn: () => api.getTest(testId) });
  if (test.isPending) {
    return (
      <LoadingState
        page
        label={t("states.loading", { ns: "app" })}
        retryLabel={t("states.retry", { ns: "app" })}
      />
    );
  }
  if (test.isError) {
    if (test.error instanceof ApiError && test.error.status === 404) {
      return <NotFoundPage />;
    }
    if (test.error instanceof ApiError && test.error.status === 410) {
      return (
        <Page title={t("withdrawn.title")}>
          <Notice kind="warning">
            <span role="alert">{t("withdrawn.message")}</span>
          </Notice>
          <p>
            <Link to="/library">{t("backToLibrary")}</Link>
          </p>
        </Page>
      );
    }
    return (
      <QueryError
        page
        error={test.error}
        onRetry={() => {
          void test.refetch();
        }}
      />
    );
  }
  const detail = test.data;
  const hasIncomplete = detail.sections.some((section) => !section.complete);
  return (
    <Page title={detail.title}>
      <TestBadges source={detail.source} trust={detail.trust} skills={[]} labels={detail.labels} />
      <p>{t(`visibility.${detail.visibility === "contribute" ? "contribute" : "private"}`)}</p>
      {hasIncomplete ? <Notice kind="info">{t("partial")}</Notice> : null}
      {detail.sections.length === 0 ? <EmptyState message={t("sections.empty")} /> : null}
      <ul className="library-list" aria-label={t("sections.list")}>
        {detail.sections.map((section) => {
          const lockReasons = section.exam_allowed
            ? []
            : section.reasons.length > 0
              ? section.reasons
              : ["UNKNOWN"];
          return (
            <li key={section.skill} className="library-row">
              <h2 className="library-row__title">{text.skill(section.skill)}</h2>
              <p>
                <Badge tone={section.complete ? "success" : "warning"}>
                  {section.complete ? t("sections.complete") : t("sections.incomplete")}
                </Badge>
              </p>
              <ExamStart sectionId={section.id} skill={section.skill} lockReasons={lockReasons} />
              {section.skill === "listening" ? (
                <PracticeStart sectionId={section.id} lockReasons={lockReasons} />
              ) : null}
            </li>
          );
        })}
      </ul>
      <p>
        <Link to="/library">{t("backToLibrary")}</Link>
      </p>
    </Page>
  );
}
