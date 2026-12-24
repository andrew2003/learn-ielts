import type { LearningComponents, createGatewayClient } from "@learn-ielts/api";

import { unwrap } from "./unwrap";

type Schemas = LearningComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type Card = Schemas["Card"];
export type CardMerged = Schemas["CardMerged"];
export type CardPage = Schemas["CardPage"];
export type CardSummary = Schemas["CardSummary"];
export type CardState = Schemas["CardState"];
export type CardField = Schemas["CardField"];
export type CardEditOp = Schemas["CardEditOp"];
export type CardUpdateResult = Schemas["CardUpdateResult"];
export type CreateCardRequest = Schemas["CreateCardRequest"];
export type SetCardStateRequest = Schemas["SetCardStateRequest"];
export type DictionaryLookup = Schemas["DictionaryLookup"];
export type DictionaryEntry = Schemas["DictionaryEntry"];
export type LocalizedText = Schemas["LocalizedText"];
export type MemoryKind = Schemas["MemoryKind"];
export type ReviewRating = Schemas["ReviewRating"];
export type ReviewGame = Schemas["ReviewGame"];
export type GameKind = Schemas["GameKind"];
export type GameChoice = Schemas["GameChoice"];
export type GameItem = Schemas["GameItem"];
export type GameRound = Schemas["GameRound"];
export type NextDue = Schemas["NextDue"];
/** Offline the next due dates are unknown: only the server computes them. */
export type ReviewItem = Omit<Schemas["ReviewItem"], "next_due"> & { next_due?: NextDue };
export type ReviewQueue = Omit<Schemas["ReviewQueue"], "items"> & { items: ReviewItem[] };
export type ReviewInput = Schemas["ReviewInput"];
export type ReviewUndoInput = Schemas["ReviewUndoInput"];
export type ReviewOp = ReviewInput | ReviewUndoInput;
export type SyncReviewsResult = Schemas["SyncReviewsResult"];
export type CardClips = Schemas["CardClips"];
export type WordClip = Schemas["WordClip"];
export type CardContextInput = Schemas["CardContextInput"];
export type CardImportRequest = Schemas["CardImportRequest"];
export type CardImportPreview = Schemas["CardImportPreview"];
export type CardImportRow = Schemas["CardImportRow"];
export type CardImportResult = Schemas["CardImportResult"];

export type DeckSummary = Schemas["DeckSummary"];
export type DeckPage = Schemas["DeckPage"];
export type DeckDetail = Schemas["DeckDetail"];
export type DeckItem = Schemas["DeckItem"];
export type DeckVisibility = Schemas["DeckVisibility"];
export type CreateDeckRequest = Schemas["CreateDeckRequest"];
export type UpdateDeckRequest = Schemas["UpdateDeckRequest"];
export type AddDeckCardsResult = Schemas["AddDeckCardsResult"];
export type VocabProgress = Schemas["VocabProgress"];

export interface CardQuery {
  q?: string;
  state?: CardState;
  needsCheck?: boolean;
  limit: number;
}

export interface VocabularyCalls {
  lookupWord: (q: string) => Promise<DictionaryLookup>;
  listCards: (query: CardQuery, cursor: string | null) => Promise<CardPage>;
  createCard: (body: CreateCardRequest, key: string) => Promise<Card | CardMerged>;
  getCard: (cardId: string) => Promise<Card>;
  updateCard: (cardId: string, ops: CardEditOp[], key: string) => Promise<CardUpdateResult>;
  deleteCard: (cardId: string, revision: number, key: string) => Promise<void>;
  restoreCard: (cardId: string, key: string) => Promise<Card>;
  setCardState: (cardId: string, body: SetCardStateRequest, key: string) => Promise<Card>;
  verifyCardWithCambridge: (cardId: string, verified: boolean, key: string) => Promise<Card>;
  autofillCard: (cardId: string, key: string) => Promise<unknown>;
  getCardClips: (cardId: string) => Promise<CardClips>;
  addCardContext: (cardId: string, body: CardContextInput, key: string) => Promise<Card>;
  getReviewQueue: (games: boolean) => Promise<ReviewQueue>;
  syncReviews: (items: ReviewOp[], key: string) => Promise<SyncReviewsResult>;
  startGameRound: (kind: GameKind, size: number, key: string) => Promise<GameRound>;
  previewCardImport: (body: CardImportRequest, key: string) => Promise<CardImportPreview>;
  commitCardImport: (
    importId: string,
    skipRows: number[],
    key: string,
  ) => Promise<CardImportResult>;
  listDecks: (limit: number, cursor: string | null) => Promise<DeckPage>;
  createDeck: (body: CreateDeckRequest, key: string) => Promise<DeckSummary>;
  getDeck: (deckId: string, limit: number, cursor: string | null) => Promise<DeckDetail>;
  updateDeck: (deckId: string, body: UpdateDeckRequest, key: string) => Promise<DeckSummary>;
  deleteDeck: (deckId: string, key: string) => Promise<void>;
  /** Without `itemIds` the whole deck is added. */
  addDeckCards: (
    deckId: string,
    itemIds: string[] | null,
    key: string,
  ) => Promise<AddDeckCardsResult>;
  getVocabProgress: () => Promise<VocabProgress>;
}

export function vocabularyCalls(raw: Raw, write: WriteHeaders): VocabularyCalls {
  const card = (cardId: string) => ({ card_id: cardId });
  const deck = (deckId: string) => ({ deck_id: deckId });
  const page = (limit: number, cursor: string | null) =>
    cursor === null ? { limit } : { limit, cursor };
  return {
    listDecks: (limit, cursor) =>
      unwrap(raw.GET("/api/v1/decks", { params: { query: page(limit, cursor) } })),
    createDeck: (body, key) =>
      unwrap(raw.POST("/api/v1/decks", { params: { header: write(key) }, body })),
    getDeck: (deckId, limit, cursor) =>
      unwrap(
        raw.GET("/api/v1/decks/{deck_id}", {
          params: { path: deck(deckId), query: page(limit, cursor) },
        }),
      ),
    updateDeck: (deckId, body, key) =>
      unwrap(
        raw.PATCH("/api/v1/decks/{deck_id}", {
          params: { path: deck(deckId), header: write(key) },
          body,
        }),
      ),
    deleteDeck: async (deckId, key) => {
      await unwrap(
        raw.DELETE("/api/v1/decks/{deck_id}", {
          params: { path: deck(deckId), header: write(key) },
        }),
      );
    },
    addDeckCards: (deckId, itemIds, key) =>
      unwrap(
        raw.POST("/api/v1/decks/{deck_id}/add", {
          params: { path: deck(deckId), header: write(key) },
          body: itemIds === null ? {} : { item_ids: itemIds },
        }),
      ),
    getVocabProgress: () => unwrap(raw.GET("/api/v1/progress/vocab")),
    lookupWord: (q) => unwrap(raw.GET("/api/v1/dictionary/lookup", { params: { query: { q } } })),
    listCards: (query, cursor) =>
      unwrap(
        raw.GET("/api/v1/cards", {
          params: {
            query: {
              limit: query.limit,
              ...(query.q === undefined ? {} : { q: query.q }),
              ...(query.state === undefined ? {} : { state: query.state }),
              ...(query.needsCheck === undefined ? {} : { needs_check: query.needsCheck }),
              ...(cursor === null ? {} : { cursor }),
            },
          },
        }),
      ),
    createCard: (body, key) =>
      unwrap<Card | CardMerged>(
        raw.POST("/api/v1/cards", { params: { header: write(key) }, body }),
      ),
    getCard: (cardId) =>
      unwrap(raw.GET("/api/v1/cards/{card_id}", { params: { path: card(cardId) } })),
    updateCard: (cardId, ops, key) =>
      unwrap(
        raw.PATCH("/api/v1/cards/{card_id}", {
          params: { path: card(cardId), header: write(key) },
          body: { ops },
        }),
      ),
    deleteCard: async (cardId, revision, key) => {
      await unwrap(
        raw.DELETE("/api/v1/cards/{card_id}", {
          params: { path: card(cardId), query: { revision }, header: write(key) },
        }),
      );
    },
    restoreCard: (cardId, key) =>
      unwrap(
        raw.POST("/api/v1/cards/{card_id}/restore", {
          params: { path: card(cardId), header: write(key) },
        }),
      ),
    setCardState: (cardId, body, key) =>
      unwrap(
        raw.POST("/api/v1/cards/{card_id}/state", {
          params: { path: card(cardId), header: write(key) },
          body,
        }),
      ),
    verifyCardWithCambridge: (cardId, verified, key) =>
      unwrap(
        raw.POST("/api/v1/cards/{card_id}/verify-cambridge", {
          params: { path: card(cardId), header: write(key) },
          body: { verified },
        }),
      ),
    autofillCard: (cardId, key) =>
      unwrap(
        raw.POST("/api/v1/cards/{card_id}/autofill", {
          params: { path: card(cardId), header: write(key) },
        }),
      ),
    getCardClips: (cardId) =>
      unwrap(raw.GET("/api/v1/cards/{card_id}/clips", { params: { path: card(cardId) } })),
    addCardContext: (cardId, body, key) =>
      unwrap(
        raw.POST("/api/v1/cards/{card_id}/contexts", {
          params: { path: card(cardId), header: write(key) },
          body,
        }),
      ),
    getReviewQueue: (games) =>
      unwrap(raw.GET("/api/v1/reviews/queue", { params: { query: { games } } })),
    syncReviews: (items, key) =>
      unwrap(
        raw.POST("/api/v1/sync/reviews", {
          params: { header: write(key) },
          // The clock of this device at the moment of this send, not when the review was made.
          body: { sent_at: new Date().toISOString(), items },
        }),
      ),
    startGameRound: (kind, size, key) =>
      unwrap(
        raw.POST("/api/v1/games/{kind}/rounds", {
          params: { path: { kind }, header: write(key) },
          body: { size },
        }),
      ),
    previewCardImport: (body, key) =>
      unwrap(raw.POST("/api/v1/cards/imports", { params: { header: write(key) }, body })),
    commitCardImport: (importId, skipRows, key) =>
      unwrap(
        raw.POST("/api/v1/cards/imports/{import_id}/commit", {
          params: { path: { import_id: importId }, header: write(key) },
          body: { skip_rows: skipRows },
        }),
      ),
  };
}
