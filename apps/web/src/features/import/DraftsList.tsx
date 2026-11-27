import { Badge, Button, EmptyState, LoadingState } from "@learn-ielts/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { useSession } from "../../api/session";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { formatDateTime } from "./format";

export const DRAFTS_KEY = ["imports"] as const;
const KINDS = ["test", "book", "speaking_set"];
const STATES = [
  "uploaded",
  "checked",
  "paged",
  "tests_detected",
  "tests_selected",
  "recognized",
  "transcribed",
  "aligned",
  "preview",
  "completed",
  "failed",
  "rejected",
];

export function DraftsList({ onAddFiles }: { onAddFiles: () => void }) {
  const { t } = useTranslation("import");
  const api = useApi();
  const { language } = useSettings();
  const me = useSession().data;
  const drafts = useInfiniteQuery({
    queryKey: DRAFTS_KEY,
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) => api.listImports(pageParam),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
  });
  const items = drafts.data?.pages.flatMap((page) => page.items) ?? [];
  return (
    <section aria-labelledby="import-drafts">
      <h2 id="import-drafts">{t("drafts.title")}</h2>
      {drafts.isPending ? (
        <LoadingState
          label={t("states.loading", { ns: "app" })}
          retryLabel={t("states.retry", { ns: "app" })}
          onRetry={() => {
            void drafts.refetch();
          }}
        />
      ) : null}
      {drafts.isError && items.length === 0 ? (
        <QueryError
          error={drafts.error}
          onRetry={() => {
            void drafts.refetch();
          }}
        />
      ) : null}
      {drafts.isSuccess && items.length === 0 ? (
        <EmptyState
          message={t("drafts.empty")}
          action={<Button onClick={onAddFiles}>{t("drafts.emptyAction")}</Button>}
        />
      ) : null}
      {items.length > 0 ? (
        <ul className="import-drafts" aria-label={t("drafts.list")}>
          {items.map((draft) => (
            <li key={draft.id} className="import-draft">
              <div>
                <p className="import-row__name">
                  {t(`drafts.kind.${KINDS.includes(draft.kind) ? draft.kind : "other"}`)}{" "}
                  <Badge>
                    {t(`drafts.state.${STATES.includes(draft.state) ? draft.state : "other"}`)}
                  </Badge>
                </p>
                <p className="import-row__meta">
                  {t("drafts.created", {
                    date: formatDateTime(draft.created_at, language, me?.tz),
                  })}
                </p>
              </div>
              <Link to={`/import/${draft.id}`} className="ui-button ui-button--secondary">
                {t("drafts.open")}
              </Link>
            </li>
          ))}
        </ul>
      ) : null}
      {drafts.isError && items.length > 0 ? (
        <QueryError
          error={drafts.error}
          onRetry={() => {
            void drafts.fetchNextPage();
          }}
        />
      ) : null}
      {drafts.hasNextPage ? (
        <Button
          variant="secondary"
          loading={drafts.isFetchingNextPage}
          onClick={() => {
            void drafts.fetchNextPage();
          }}
        >
          {t("drafts.loadMore")}
        </Button>
      ) : null}
    </section>
  );
}
