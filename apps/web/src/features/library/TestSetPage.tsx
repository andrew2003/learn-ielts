import { LoadingState } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { TestRow, useBadgeTexts } from "./TestRow";

export function TestSetPage() {
  const { t } = useTranslation("library");
  const { setId = "" } = useParams();
  const api = useApi();
  const text = useBadgeTexts();
  const set = useQuery({ queryKey: ["test-set", setId], queryFn: () => api.getTestSet(setId) });
  if (set.isPending) {
    return (
      <LoadingState
        page
        label={t("states.loading", { ns: "app" })}
        retryLabel={t("states.retry", { ns: "app" })}
      />
    );
  }
  if (set.isError) {
    if (set.error instanceof ApiError && set.error.status === 404) {
      return <NotFoundPage />;
    }
    return (
      <QueryError
        page
        error={set.error}
        onRetry={() => {
          void set.refetch();
        }}
      />
    );
  }
  return (
    <Page title={set.data.title}>
      <p>
        {t("sets.count", { count: set.data.test_count })} · {text.source(set.data.source)}
      </p>
      <p>
        <Link to="/library">{t("backToLibrary")}</Link>
      </p>
      <ul className="library-list" aria-label={t("tests.list")}>
        {set.data.tests.map((test) => (
          <TestRow key={test.id} test={test} />
        ))}
      </ul>
    </Page>
  );
}
