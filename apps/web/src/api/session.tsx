import { useQuery } from "@tanstack/react-query";
import type { QueryClient } from "@tanstack/react-query";
import { Navigate, useLocation } from "react-router";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { LoadingState } from "@learn-ielts/ui";

import { useApi } from "./context";
import type { Me } from "./client";
import { ApiError } from "./errors";
import { QueryError } from "../app/QueryError";

export const ME_KEY = ["me"] as const;

/** `null` means "not signed in". */
export function useSession() {
  const api = useApi();
  return useQuery<Me | null>({
    queryKey: ME_KEY,
    staleTime: 60_000,
    queryFn: async () => {
      try {
        return await api.getMe();
      } catch (error) {
        if (error instanceof ApiError && error.status === 401) {
          return null;
        }
        throw error;
      }
    },
  });
}

export function markSignedOut(queryClient: QueryClient): void {
  queryClient.removeQueries({ predicate: (query) => query.queryKey[0] !== ME_KEY[0] });
  queryClient.setQueryData<Me | null>(ME_KEY, null);
}

export function loginPath(next: string): string {
  return next === "/" ? "/login" : `/login?next=${encodeURIComponent(next)}`;
}

export function RequireSession({ children }: { children: ReactNode }) {
  const { t } = useTranslation("app");
  const session = useSession();
  const location = useLocation();
  if (session.isPending) {
    return <LoadingState page label={t("states.loading")} retryLabel={t("states.retry")} />;
  }
  if (session.isError) {
    return (
      <QueryError
        error={session.error}
        page
        onRetry={() => {
          void session.refetch();
        }}
      />
    );
  }
  if (session.data === null) {
    return <Navigate replace to={loginPath(`${location.pathname}${location.search}`)} />;
  }
  return children;
}
