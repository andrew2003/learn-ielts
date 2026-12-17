import type { QueryClient } from "@tanstack/react-query";

import { ApiError } from "../../api/errors";

export const vocabKeys = {
  all: ["vocab"] as const,
  queues: ["vocab", "queue"] as const,
  queue: (games: boolean) => ["vocab", "queue", games] as const,
  cards: ["vocab", "cards"] as const,
  collocations: ["vocab", "collocations"] as const,
  decks: ["vocab", "decks"] as const,
  deck: (deckId: string) => ["vocab", "deck", deckId] as const,
  card: (cardId: string) => ["vocab", "card", cardId] as const,
  clips: (cardId: string) => ["vocab", "clips", cardId] as const,
};

/** Numbers only, so an exam does not lock them: kept outside the vocabulary keys. */
export const STATS_KEY = ["vocab-stats"] as const;

/** What a read answers while an exam is open: it replaces any word that was held before. */
export const LOCKED = { examLocked: true } as const;
export type Locked = typeof LOCKED;

// Compared by shape: the query cache may hand back a copy.
export const isLocked = (value: unknown): value is Locked =>
  typeof value === "object" && value !== null && "examLocked" in value;

export const isExamError = (error: unknown): boolean =>
  error instanceof ApiError && error.status === 409 && error.code === "EXAM_IN_PROGRESS";

const examListeners = new Set<() => void>();

const announceExam = () => {
  for (const listener of examListeners) {
    listener();
  }
};

/** For words held outside the query cache. Returns the unsubscribe. */
export function onExamFound(listener: () => void): () => void {
  examListeners.add(listener);
  return () => {
    examListeners.delete(listener);
  };
}

/** Takes every word off the screen, also on the pages behind a dialog. */
export async function lockVocab(queries: QueryClient): Promise<void> {
  announceExam();
  await queries.cancelQueries({ queryKey: vocabKeys.all });
  // Paged lists keep their shape; every other entry is replaced whole.
  const paged: readonly string[] = [
    vocabKeys.cards[1],
    vocabKeys.collocations[1],
    vocabKeys.decks[1],
    "deck",
  ];
  queries.setQueriesData(
    { queryKey: vocabKeys.all, predicate: (query) => paged.includes(String(query.queryKey[1])) },
    { pages: [LOCKED], pageParams: [null] },
  );
  queries.setQueriesData(
    { queryKey: vocabKeys.all, predicate: (query) => !paged.includes(String(query.queryKey[1])) },
    LOCKED,
  );
}

export async function orLocked<T>(pending: Promise<T>): Promise<T | Locked> {
  try {
    return await pending;
  } catch (error) {
    if (isExamError(error)) {
      announceExam();
      return LOCKED;
    }
    throw error;
  }
}
