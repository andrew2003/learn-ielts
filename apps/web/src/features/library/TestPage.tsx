import { Badge, Button, EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { EXAM_ROOM_AVAILABLE } from "./exam-room";
import { TestBadges, useBadgeTexts } from "./TestRow";

const REASONS = ["MISSING_QUESTIONS", "MISSING_ANSWERS", "MISSING_AUDIO"];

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
          const locked = !section.exam_allowed || !EXAM_ROOM_AVAILABLE;
          const reasonId = `reason-${section.skill}`;
          const reasons = !section.exam_allowed
            ? section.reasons.length > 0
              ? section.reasons
              : ["UNKNOWN"]
            : ["ROOM"];
          return (
            <li key={section.skill} className="library-row">
              <h2 className="library-row__title">{text.skill(section.skill)}</h2>
              <p>
                <Badge tone={section.complete ? "success" : "warning"}>
                  {section.complete ? t("sections.complete") : t("sections.incomplete")}
                </Badge>
              </p>
              <Button
                aria-disabled={locked ? true : undefined}
                aria-describedby={locked ? reasonId : undefined}
              >
                {t("sections.exam")}
              </Button>
              {locked ? (
                <ul id={reasonId} className="library-reasons">
                  {reasons.map((reason) => (
                    <li key={reason}>
                      {reason === "ROOM"
                        ? t("reason.ROOM")
                        : t(`reason.${REASONS.includes(reason) ? reason : "UNKNOWN"}`)}
                    </li>
                  ))}
                </ul>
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
