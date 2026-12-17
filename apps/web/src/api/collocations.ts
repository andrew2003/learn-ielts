import type { LearningComponents, createGatewayClient } from "@learn-ielts/api";

import { unwrap } from "./unwrap";

type Schemas = LearningComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type Collocation = Schemas["Collocation"];
export type CollocationSummary = Schemas["CollocationSummary"];
export type CollocationPage = Schemas["CollocationPage"];
export type CollocationMerged = Schemas["CollocationMerged"];
export type CreateCollocationRequest = Schemas["CreateCollocationRequest"];
export type CollocationEditOp = Schemas["CollocationEditOp"];
export type CollocationField = Schemas["CollocationField"];
export type CollocationUpdateResult = Schemas["CollocationUpdateResult"];
export type CollocationPattern = Schemas["CollocationPattern"];
export type CollocationRegister = Schemas["CollocationRegister"];
export type CollocationProgress = Schemas["CollocationProgress"];
export type CollocationSession = Schemas["CollocationSession"];
export type CollocationSessionItem = Schemas["CollocationSessionItem"];
export type CollocationAnswerRequest = Schemas["CollocationAnswerRequest"];
export type CollocationAnswerResult = Schemas["CollocationAnswerResult"];
export type L1Match = Schemas["L1Match"];

export type CollocationSuggestion = Schemas["CollocationSuggestion"];
export type CollocationSuggestions = Schemas["CollocationSuggestions"];
export type SentenceCheckData = Schemas["CollocationSentenceCheck"];

export interface CollocationQuery {
  q?: string;
  state?: Schemas["CardState"];
  pattern?: CollocationPattern;
  l1Match?: L1Match;
  limit: number;
}

export interface CollocationCalls {
  listCollocations: (query: CollocationQuery, cursor: string | null) => Promise<CollocationPage>;
  createCollocation: (
    body: CreateCollocationRequest,
    key: string,
  ) => Promise<Collocation | CollocationMerged>;
  getCollocation: (collocationId: string) => Promise<Collocation>;
  updateCollocation: (
    collocationId: string,
    ops: CollocationEditOp[],
    key: string,
  ) => Promise<CollocationUpdateResult>;
  deleteCollocation: (collocationId: string, revision: number, key: string) => Promise<void>;
  restoreCollocation: (collocationId: string, key: string) => Promise<Collocation>;
  getCollocationProgress: () => Promise<CollocationProgress>;
  listCollocationSuggestions: () => Promise<CollocationSuggestions>;
  startCollocationSession: (limit: number, key: string) => Promise<CollocationSession>;
  answerCollocationStep: (
    sessionId: string,
    body: CollocationAnswerRequest,
    key: string,
  ) => Promise<CollocationAnswerResult>;
}

export function collocationCalls(raw: Raw, write: WriteHeaders): CollocationCalls {
  const one = (collocationId: string) => ({ collocation_id: collocationId });
  return {
    listCollocations: (query, cursor) =>
      unwrap(
        raw.GET("/api/v1/collocations", {
          params: {
            query: {
              limit: query.limit,
              ...(query.q === undefined ? {} : { q: query.q }),
              ...(query.state === undefined ? {} : { state: query.state }),
              ...(query.pattern === undefined ? {} : { pattern: query.pattern }),
              ...(query.l1Match === undefined ? {} : { l1_match: query.l1Match }),
              ...(cursor === null ? {} : { cursor }),
            },
          },
        }),
      ),
    createCollocation: (body, key) =>
      unwrap<Collocation | CollocationMerged>(
        raw.POST("/api/v1/collocations", { params: { header: write(key) }, body }),
      ),
    getCollocation: (collocationId) =>
      unwrap(
        raw.GET("/api/v1/collocations/{collocation_id}", {
          params: { path: one(collocationId) },
        }),
      ),
    updateCollocation: (collocationId, ops, key) =>
      unwrap(
        raw.PATCH("/api/v1/collocations/{collocation_id}", {
          params: { path: one(collocationId), header: write(key) },
          body: { ops },
        }),
      ),
    deleteCollocation: async (collocationId, revision, key) => {
      await unwrap(
        raw.DELETE("/api/v1/collocations/{collocation_id}", {
          params: { path: one(collocationId), query: { revision }, header: write(key) },
        }),
      );
    },
    restoreCollocation: (collocationId, key) =>
      unwrap(
        raw.POST("/api/v1/collocations/{collocation_id}/restore", {
          params: { path: one(collocationId), header: write(key) },
        }),
      ),
    getCollocationProgress: () => unwrap(raw.GET("/api/v1/progress/collocations")),
    listCollocationSuggestions: () => unwrap(raw.GET("/api/v1/collocations/suggestions")),
    startCollocationSession: (limit, key) =>
      unwrap(
        raw.POST("/api/v1/collocations/sessions", {
          params: { header: write(key) },
          body: { limit },
        }),
      ),
    answerCollocationStep: (sessionId, body, key) =>
      unwrap(
        raw.POST("/api/v1/collocations/sessions/{session_id}/answers", {
          params: { path: { session_id: sessionId }, header: write(key) },
          body,
        }),
      ),
  };
}
