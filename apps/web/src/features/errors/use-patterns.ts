import { useInfiniteQuery } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";

import { useApi } from "../../api/context";
import type { ErrorPatternSummary, PatternTab } from "../../api/learning";
import { activeSnoozes, now, requestLimit } from "./prefs";
import type { ErrorBookPrefs } from "./prefs";

export const MAX_FILTER_PAGES = 10;
export const FILTER_PAGE_SIZE = 50;

export interface PatternFilters {
  skill: string;
  cause: string;
  code: string;
}

export const NO_FILTERS: PatternFilters = { skill: "", cause: "", code: "" };

export function matchesFilters(pattern: ErrorPatternSummary, filters: PatternFilters): boolean {
  return (
    (filters.cause === "" || pattern.cause === filters.cause) &&
    (filters.code === "" || pattern.code === filters.code)
  );
}

export function usePatternPages(tab: PatternTab, filters: PatternFilters, limit?: number) {
  const api = useApi();
  const skill = filters.skill === "" ? undefined : (filters.skill as "listening");
  return useInfiniteQuery({
    queryKey: ["error-patterns", tab, filters.skill, limit ?? null],
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) =>
      api.listErrorPatterns(
        {
          tab,
          ...(skill === undefined ? {} : { skill }),
          ...(limit === undefined ? {} : { limit }),
        },
        pageParam,
      ),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
  });
}

/** The short list: the learner's own number of cards, minus the ones set aside for a day. */
export function useToFix(prefs: ErrorBookPrefs) {
  const snoozed = useMemo(() => activeSnoozes(prefs, now()), [prefs.snoozed]);
  const limit = requestLimit(prefs.count, snoozed.length);
  const query = usePatternPages("to_fix", { skill: "", cause: "", code: "" }, limit);
  const items = useMemo(
    () =>
      (query.data?.pages[0]?.items ?? [])
        .filter((pattern) => !snoozed.includes(pattern.id))
        .slice(0, prefs.count),
    [query.data, prefs.count, snoozed],
  );
  return { query, items, snoozedCount: snoozed.length };
}

/** The "All" and "Fixed" lists; a cause or code filter keeps loading pages (at most ten). */
export function useAllPatterns(tab: "all" | "fixed", filters: PatternFilters) {
  const query = usePatternPages(tab, filters, FILTER_PAGE_SIZE);
  const pages = query.data?.pages ?? [];
  const filtering = filters.cause !== "" || filters.code !== "";
  const needsMore = filtering && query.hasNextPage && pages.length < MAX_FILTER_PAGES;
  const { fetchNextPage, isFetchingNextPage, isError } = query;
  const loadNext = needsMore && !isFetchingNextPage && !isError;
  useEffect(() => {
    if (loadNext) {
      void fetchNextPage();
    }
  }, [loadNext, fetchNextPage, pages.length]);
  const items = pages.flatMap((page) => page.items).filter((p) => matchesFilters(p, filters));
  const truncated = filtering && query.hasNextPage && pages.length >= MAX_FILTER_PAGES;
  return { query, items, truncated, loadingMore: needsMore };
}
