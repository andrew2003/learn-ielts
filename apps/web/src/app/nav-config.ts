import type { IconName } from "@learn-ielts/ui";

export type MenuLabelKey =
  | "menu.home"
  | "menu.listening"
  | "menu.reading"
  | "menu.writing"
  | "menu.speaking"
  | "menu.exam"
  | "menu.vocabulary"
  | "menu.grammar"
  | "menu.errorBook"
  | "menu.progress"
  | "menu.library"
  | "menu.practice"
  | "menu.more";

export interface NavItem {
  path: string;
  labelKey: MenuLabelKey;
  icon: IconName;
  status: "available" | "soon";
}

const item = (
  path: string,
  labelKey: MenuLabelKey,
  icon: IconName,
  status: NavItem["status"] = "soon",
): NavItem => ({ path, labelKey, icon, status });

const HOME = item("/", "menu.home", "home", "available");
const LISTENING = item("/listening", "menu.listening", "listening", "available");
const READING = item("/reading", "menu.reading", "reading");
const WRITING = item("/writing", "menu.writing", "writing");
const SPEAKING = item("/speaking", "menu.speaking", "speaking");
const EXAM = item("/exam", "menu.exam", "exam");
const VOCABULARY = item("/vocabulary", "menu.vocabulary", "vocabulary", "available");
const GRAMMAR = item("/grammar", "menu.grammar", "grammar", "available");
const ERROR_BOOK = item("/error-book", "menu.errorBook", "errorBook", "available");
const PROGRESS = item("/progress", "menu.progress", "progress");
const LIBRARY = item("/library", "menu.library", "library", "available");
const PRACTICE = item("/practice", "menu.practice", "practice", "available");
const MORE = item("/more", "menu.more", "more", "available");

/** Computer menu, in the order the user sees it. */
export const DESKTOP_MENU: readonly NavItem[] = [
  HOME,
  LISTENING,
  READING,
  WRITING,
  SPEAKING,
  EXAM,
  VOCABULARY,
  GRAMMAR,
  ERROR_BOOK,
  PROGRESS,
  LIBRARY,
];

/** Phone bottom bar. */
export const PHONE_BAR: readonly NavItem[] = [HOME, PRACTICE, VOCABULARY, ERROR_BOOK, MORE];

/** The four skills and the full test, listed on /practice. */
export const PRACTICE_LINKS: readonly NavItem[] = [LISTENING, READING, WRITING, SPEAKING, EXAM];

/** Links on /more (account and sign out are added by the page). */
export const MORE_LINKS: readonly NavItem[] = [GRAMMAR, PROGRESS, LIBRARY];

/** Every route that is only a "soon" page today. */
export const SOON_ROUTES: readonly NavItem[] = [...DESKTOP_MENU, ...PHONE_BAR].filter(
  (entry, index, all) =>
    entry.status === "soon" && all.findIndex((o) => o.path === entry.path) === index,
);
