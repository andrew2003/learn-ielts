import { EmptyState, ErrorState } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { errorText } from "../api/error-text";
import { ApiError, NetworkError, NotDownloadedError } from "../api/errors";

export interface QueryErrorProps {
  error: unknown;
  onRetry?: () => void;
  page?: boolean;
}

/** Network trouble, a fixable problem or a system error, chosen from what was thrown. */
export function QueryError({ error, onRetry, page = false }: QueryErrorProps) {
  const { t } = useTranslation("app");
  const retry = onRetry === undefined ? {} : { onRetry, retryLabel: t("states.retry") };
  if (error instanceof NotDownloadedError) {
    return (
      <EmptyState
        message={t("states.notDownloaded")}
        action={
          <Link className="ui-button ui-button--primary" to="/settings#offline">
            {t("states.openOffline")}
          </Link>
        }
      />
    );
  }
  if (error instanceof NetworkError) {
    return (
      <ErrorState
        kind="fixable"
        page={page}
        title={t("states.networkTitle")}
        message={t("states.networkMessage")}
        {...retry}
      />
    );
  }
  const system = !(error instanceof ApiError) || error.status >= 500;
  if (system) {
    return (
      <ErrorState
        kind="system"
        page={page}
        title={t("states.systemTitle")}
        message={t("states.systemMessage")}
        traceLabel={t("states.traceId")}
        copyLabel={t("states.copy")}
        copiedLabel={t("states.copied")}
        {...(error instanceof ApiError && error.traceId !== undefined
          ? { traceId: error.traceId }
          : {})}
        {...retry}
      />
    );
  }
  return <ErrorState kind="fixable" page={page} title={errorText(t, error)} {...retry} />;
}
