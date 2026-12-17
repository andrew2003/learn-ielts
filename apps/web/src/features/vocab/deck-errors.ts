import { ApiError } from "../../api/errors";

const CODES = ["DECK_LIMIT", "DECK_FULL", "UNKNOWN_CARD", "UNKNOWN_ITEM"] as const;
export type DeckError = (typeof CODES)[number] | "other";

export function deckError(error: unknown): DeckError {
  const found =
    error instanceof ApiError
      ? error.errors.map((item) => CODES.find((code) => code === item.code)).find(Boolean)
      : undefined;
  return found ?? "other";
}

export const isDeckGone = (error: unknown): boolean =>
  error instanceof ApiError && error.status === 404;

export const isSystemDeck = (error: unknown): boolean =>
  error instanceof ApiError && error.code === "SYSTEM_DECK";
