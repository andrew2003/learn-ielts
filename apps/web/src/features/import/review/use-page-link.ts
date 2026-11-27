import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";

import type { PageLink } from "../../../api/content";
import { useApi } from "../../../api/context";

/** A link is renewed this long before it dies, or halfway through a shorter life. */
export const LINK_MARGIN_MS = 60_000;
const MIN_RENEW_MS = 1000;

/** How long after it arrived a link with this life stays good to use. */
export function usableFor(lifeMs: number): number {
  return Math.max(0, lifeMs - Math.min(LINK_MARGIN_MS, lifeMs / 2));
}

function lifeOf(link: PageLink, arrivedAt: number): number {
  return Date.parse(link.expires_at) - arrivedAt;
}

/** Asks again for a link before it dies. */
export function useRenewal(
  expiresAt: string | undefined,
  arrivedAt: number,
  refetch: () => Promise<unknown>,
): void {
  useEffect(() => {
    if (expiresAt === undefined) {
      return undefined;
    }
    const wait = Math.max(MIN_RENEW_MS, usableFor(Date.parse(expiresAt) - arrivedAt));
    const timer = setTimeout(() => {
      void refetch();
    }, wait);
    return () => {
      clearTimeout(timer);
    };
  }, [expiresAt, arrivedAt, refetch]);
}

export const pageLinkKey = (importId: string, page: number) =>
  ["page-link", importId, page] as const;

export function usePageLink(importId: string, page: number) {
  const api = useApi();
  const query = useQuery({
    queryKey: pageLinkKey(importId, page),
    queryFn: () => api.getImportPage(importId, page),
    retry: false,
    staleTime: (found) =>
      found.state.data === undefined
        ? 0
        : usableFor(lifeOf(found.state.data, found.state.dataUpdatedAt)),
  });
  useRenewal(query.data?.expires_at, query.dataUpdatedAt, query.refetch);
  return query;
}
