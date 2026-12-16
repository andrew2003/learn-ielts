export const ERROR_BOOK_PREFS_KEY = "learn-ielts:error-book-prefs:v1";
export const DEFAULT_COUNT = 3;
export const MAX_COUNT = 10;
export const SNOOZE_MS = 24 * 60 * 60 * 1000;
export const MAX_LIMIT = 100;

export interface ErrorBookPrefs {
  count: number;
  snoozed: Record<string, string>;
  careless: Record<string, number>;
  notYet: Record<string, string>;
}

export const DEFAULT_PREFS: ErrorBookPrefs = {
  count: DEFAULT_COUNT,
  snoozed: {},
  careless: {},
  notYet: {},
};

let clock: () => number = () => Date.now();

/** Tests replace the clock so no real time has to pass. */
export function setErrorBookClock(next: (() => number) | null): void {
  clock = next ?? (() => Date.now());
}

export const now = (): number => clock();

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function record<T>(value: unknown, keep: (item: unknown) => item is T): Record<string, T> {
  const found: Record<string, T> = {};
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return found;
  }
  for (const [name, item] of Object.entries(value as Record<string, unknown>)) {
    if (keep(item)) {
      found[name] = item;
    }
  }
  return found;
}

const isText = (item: unknown): item is string => typeof item === "string";
const isNumber = (item: unknown): item is number =>
  typeof item === "number" && Number.isFinite(item);

export function parsePrefs(text: string | null | undefined): ErrorBookPrefs {
  try {
    const parsed: unknown = text === null || text === undefined ? null : JSON.parse(text);
    const data = (typeof parsed === "object" && parsed !== null ? parsed : {}) as Record<
      string,
      unknown
    >;
    const count = data["count"];
    return {
      count:
        typeof count === "number" && Number.isInteger(count) && count >= 1 && count <= MAX_COUNT
          ? count
          : DEFAULT_COUNT,
      snoozed: record(data["snoozed"], isText),
      careless: record(data["careless"], isNumber),
      notYet: record(data["notYet"], isText),
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export function readPrefs(): ErrorBookPrefs {
  try {
    return parsePrefs(storage()?.getItem(ERROR_BOOK_PREFS_KEY));
  } catch {
    return DEFAULT_PREFS;
  }
}

export function writePrefs(prefs: ErrorBookPrefs): void {
  try {
    storage()?.setItem(ERROR_BOOK_PREFS_KEY, JSON.stringify(prefs));
  } catch {
    // The choice then lasts for this page load only.
  }
}

/** Ids whose "Later" has not run out yet. */
export function activeSnoozes(prefs: ErrorBookPrefs, at: number): string[] {
  return Object.entries(prefs.snoozed)
    .filter(([, until]) => {
      const time = Date.parse(until);
      return Number.isFinite(time) && time > at;
    })
    .map(([id]) => id);
}

export const snoozeUntil = (at: number): string => new Date(at + SNOOZE_MS).toISOString();

/** How many cards to ask the server for so the learner still sees `count` after hiding the snoozed. */
export const requestLimit = (count: number, snoozes: number): number =>
  Math.min(MAX_LIMIT, count + snoozes);
