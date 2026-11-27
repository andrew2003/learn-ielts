import { LoadingState, Notice } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../../api/context";
import { Page } from "../../../app/Page";
import { importKey } from "../TestChoice";

export interface FinishedPanelProps {
  importId: string;
  testIds: readonly string[];
  /** Questions that keep the "Needs check" label. */
  kept: number;
}

export function FinishedPanel({ importId, testIds, kept }: FinishedPanelProps) {
  const { t } = useTranslation("import-review");
  const api = useApi();
  const state = useQuery({
    queryKey: importKey(importId),
    queryFn: () => api.getImport(importId),
    retry: false,
    refetchOnMount: "always",
    refetchOnWindowFocus: false,
  });
  return (
    <Page title={t("finished.title")}>
      <Notice kind="success">
        <p role="status">{t("finished.made")}</p>
      </Notice>
      {kept > 0 ? <p>{t("finished.kept", { count: kept })}</p> : null}
      <ul className="review-finished__links">
        {testIds.map((id, index) => (
          <li key={id}>
            <Link to={`/library/tests/${id}`}>
              {t(testIds.length > 1 ? "finished.openNth" : "finished.open", { n: index + 1 })}
            </Link>
          </li>
        ))}
      </ul>
      {state.isPending ? (
        <LoadingState label={t("finished.loading")} retryLabel={t("states.retry", { ns: "app" })} />
      ) : state.data !== undefined && state.data.state !== "completed" ? (
        <p>
          {t("finished.more")} <Link to={`/import/${importId}`}>{t("finished.moreLink")}</Link>
        </p>
      ) : (
        <p>
          <Link to="/import">{t("finished.back")}</Link>
        </p>
      )}
    </Page>
  );
}
