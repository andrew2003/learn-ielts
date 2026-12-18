import { ApiError } from "../../api/errors";

export const grammarKeys = {
  all: ["grammar"] as const,
  today: ["grammar", "today"] as const,
  topics: ["grammar", "topics"] as const,
  lesson: (code: string) => ["grammar", "lesson", code] as const,
  session: (mode: string, code: string) => ["grammar", "session", mode, code] as const,
  search: (q: string) => ["grammar", "search", q] as const,
};

export const isNotFound = (error: unknown): boolean =>
  error instanceof ApiError && error.status === 404;

export const hasCode = (error: unknown, code: string): boolean =>
  error instanceof ApiError && (error.code === code || error.errors.some((e) => e.code === code));

export const STEPS = ["examples", "rule", "practice", "use", "wrap_up"] as const;
