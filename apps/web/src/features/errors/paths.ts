export const ERROR_TABS = ["to-fix", "all", "trends", "fixed"] as const;
export type ErrorTab = (typeof ERROR_TABS)[number];

export const tabPath = (tab: ErrorTab): string => `/error-book/${tab}`;
export const detailPath = (patternId: string): string =>
  `/error-book/patterns/${encodeURIComponent(patternId)}`;
export const filteredListPath = (cause: string): string =>
  `/error-book/all?cause=${encodeURIComponent(cause)}`;
