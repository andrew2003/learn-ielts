import { Badge, Button, LoadingState } from "@learn-ielts/ui";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { QueryError } from "../../../app/QueryError";
import { useBadgeTexts } from "../../library/TestRow";
import { EmptyListening } from "./EmptyListening";
import type { ListeningSection, ListeningSections } from "./use-listening-sections";

export interface SectionsViewProps {
  data: ListeningSections;
  hint?: ReactNode;
  /** Shown instead of the "no Listening test" state, for a filter that matches nothing. */
  empty?: ReactNode;
  children: (section: ListeningSection) => ReactNode;
}

/** The states every tab that lists sections shares; the tab draws one card. */
export function SectionsView({ data, hint, empty, children }: SectionsViewProps) {
  const { t } = useTranslation("listening");
  const badge = useBadgeTexts();
  if (data.isPending) {
    return (
      <LoadingState label={t("page.loading")} retryLabel={t("page.retry")} onRetry={data.refetch} />
    );
  }
  if (data.isError && data.sections.length === 0) {
    return <QueryError error={data.error} onRetry={data.refetch} />;
  }
  if (data.sections.length === 0) {
    return empty ?? <EmptyListening />;
  }
  return (
    <>
      {hint === undefined ? null : <p>{hint}</p>}
      <ul className="listening-cards" aria-label={t("page.list")}>
        {data.sections.map((section) => (
          <li key={section.sectionId} className="listening-card">
            <h2 className="listening-card__title">{section.title}</h2>
            {section.source === "ai_made" ? (
              <p>
                <Badge tone="ai">{badge.source("ai_made")}</Badge>
              </p>
            ) : null}
            {children(section)}
          </li>
        ))}
      </ul>
      {data.isError ? <QueryError error={data.error} onRetry={data.refetch} /> : null}
      {data.hasNextPage ? (
        <Button variant="secondary" loading={data.isFetchingNextPage} onClick={data.fetchNextPage}>
          {t("page.loadMore")}
        </Button>
      ) : null}
    </>
  );
}
