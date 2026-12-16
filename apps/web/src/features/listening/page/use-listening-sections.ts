import { useInfiniteQuery, useQueries } from "@tanstack/react-query";

import type { SectionGroup } from "../../../api/content";
import type { AccentLabel } from "../drills/extract";
import { useApi } from "../../../api/context";
import { NO_FILTERS, serverFilters } from "../practice/filters";
import type { PracticeFilters } from "../practice/filters";

export interface ListeningSection {
  sectionId: string;
  testId: string;
  title: string;
  complete: boolean;
  examAllowed: boolean;
  reasons: string[];
  groups: SectionGroup[];
  source: string;
  accents: AccentLabel[];
}

/** The learner's Listening sections: the Listening tests of the library, opened one by one. */
export function useListeningSections(filters: PracticeFilters = NO_FILTERS) {
  const api = useApi();
  const server = serverFilters(filters);
  const tests = useInfiniteQuery({
    queryKey: ["tests", "listening", "", JSON.stringify(server)],
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) => api.listTests({ skill: "listening", q: "", ...server }, pageParam),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
  });
  const items = tests.data?.pages.flatMap((page) => page.items) ?? [];
  const details = useQueries({
    queries: items.map((test) => ({
      queryKey: ["test", test.id],
      queryFn: () => api.getTest(test.id),
    })),
  });
  const sections: ListeningSection[] = details.flatMap((detail) =>
    (detail.data?.sections ?? [])
      .filter((section) => section.skill === "listening")
      .map((section) => ({
        sectionId: section.id,
        testId: detail.data?.id ?? "",
        title: detail.data?.title ?? "",
        complete: section.complete,
        examAllowed: section.exam_allowed,
        reasons: section.reasons,
        groups: section.groups ?? [],
        source: detail.data?.source ?? "",
        accents: (section.parts ?? []).flatMap(({ part, accent }) =>
          accent === null ? [] : [{ part, value: accent.value, source: accent.source }],
        ),
      })),
  );
  const firstError = details.find((detail) => detail.isError)?.error;
  const waiting = tests.isPending || (items.length > 0 && details.some((d) => d.isPending));
  return {
    sections,
    isPending: waiting,
    isError: tests.isError || firstError !== undefined,
    error: tests.error ?? firstError,
    hasNextPage: tests.hasNextPage,
    isFetchingNextPage: tests.isFetchingNextPage,
    fetchNextPage: () => void tests.fetchNextPage(),
    refetch: () => {
      void tests.refetch();
      for (const detail of details) {
        if (detail.isError) {
          void detail.refetch();
        }
      }
    },
  };
}

export type ListeningSections = ReturnType<typeof useListeningSections>;
