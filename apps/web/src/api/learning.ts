import type { LearningComponents, createGatewayClient } from "@learn-ielts/api";

import { unwrap } from "./unwrap";

type Schemas = LearningComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type DiagnosisQueue = Schemas["DiagnosisQueue"];
export type DiagnosisQueueItem = Schemas["DiagnosisQueueItem"];
export type DiagnosisPrompt = Schemas["DiagnosisPrompt"];
export type DiagnosisFacts = Schemas["DiagnosisFacts"];
export type CauseSuggestion = Schemas["CauseSuggestion"];
export type SaveDiagnosisRequest = Schemas["SaveDiagnosisRequest"];
export type Diagnosis = Schemas["Diagnosis"];
export type KeywordCheck = Schemas["KeywordCheck"];
export type BlankReason = Schemas["BlankReason"];
export type DictationLevel = Schemas["DictationLevel"];
export type DictationScore = Schemas["DictationScore"];
export type SaveDictationRequest = Schemas["SaveDictationRequest"];
export type DictationSaved = Schemas["DictationSaved"];
export type SectionTranscript = Schemas["SectionTranscript"];
export type TranscriptSentence = Schemas["TranscriptSentence"];
export type ActivityBatch = Schemas["ActivityBatch"];
export type ActivityResult = Schemas["ActivityResult"];
export type ErrorPatternSummary = Schemas["ErrorPatternSummary"];
export type ErrorPatternList = Schemas["ErrorPatternList"];
export type ErrorPatternDetail = Schemas["ErrorPatternDetail"];
export type ErrorInstance = Schemas["ErrorInstance"];
export type UpdateErrorRequest = Schemas["UpdateErrorRequest"];
export type ErrorStats = Schemas["ErrorStats"];
export type ListeningLevel = Schemas["ListeningLevel"];
export type PlacementRequest = Schemas["PlaceListeningLevelRequest"];
export type ListeningSuggested = Schemas["ListeningSuggested"];
export type SuggestedLesson = Schemas["SuggestedLesson"];
export type PatternTab = "to_fix" | "all" | "fixed";
export type StatsRange = ErrorStats["range"];
export type StatsMode = ErrorStats["mode"];

export interface PatternQuery {
  tab: PatternTab;
  skill?: Schemas["Skill"];
  limit?: number;
}

export interface LearningCalls {
  getSectionTranscript: (sectionId: string) => Promise<SectionTranscript>;
  listDiagnosisQueue: (attemptId: string, limit?: number) => Promise<DiagnosisQueue>;
  getDiagnosisPrompt: (attemptId: string, questionId: string) => Promise<DiagnosisPrompt>;
  suggestDiagnosisCause: (
    attemptId: string,
    questionId: string,
    facts: DiagnosisFacts,
    key: string,
  ) => Promise<CauseSuggestion>;
  saveDiagnosis: (
    attemptId: string,
    questionId: string,
    body: SaveDiagnosisRequest,
    key: string,
  ) => Promise<Diagnosis>;
  saveDictation: (body: SaveDictationRequest, key: string) => Promise<DictationSaved>;
  recordActivity: (body: ActivityBatch, key: string) => Promise<ActivityResult>;
  listErrorPatterns: (query: PatternQuery, cursor: string | null) => Promise<ErrorPatternList>;
  getErrorPattern: (
    patternId: string,
    cursor?: string | null,
    limit?: number,
  ) => Promise<ErrorPatternDetail>;
  setErrorPatternStatus: (
    patternId: string,
    status: "fixed" | "reopen",
    key: string,
  ) => Promise<ErrorPatternSummary>;
  updateError: (errorId: string, body: UpdateErrorRequest, key: string) => Promise<ErrorInstance>;
  getErrorStats: (range: StatsRange, mode: StatsMode) => Promise<ErrorStats>;
  getListeningLevel: () => Promise<ListeningLevel>;
  placeListeningLevel: (body: PlacementRequest, key: string) => Promise<ListeningLevel>;
  getListeningSuggested: (limit: number) => Promise<ListeningSuggested>;
}

export function learningCalls(raw: Raw, write: WriteHeaders): LearningCalls {
  const pair = (attemptId: string, questionId: string) => ({
    attempt_id: attemptId,
    question_id: questionId,
  });
  return {
    getSectionTranscript: (sectionId) =>
      unwrap(
        raw.GET("/api/v1/listening/sections/{section_id}/transcript", {
          params: { path: { section_id: sectionId } },
        }),
      ),
    listDiagnosisQueue: (attemptId, limit) =>
      unwrap(
        raw.GET("/api/v1/attempts/{attempt_id}/diagnoses", {
          params: {
            path: { attempt_id: attemptId },
            query: limit === undefined ? {} : { limit },
          },
        }),
      ),
    getDiagnosisPrompt: (attemptId, questionId) =>
      unwrap(
        raw.GET("/api/v1/attempts/{attempt_id}/diagnoses/{question_id}", {
          params: { path: pair(attemptId, questionId) },
        }),
      ),
    suggestDiagnosisCause: (attemptId, questionId, facts, key) =>
      unwrap(
        raw.POST("/api/v1/attempts/{attempt_id}/diagnoses/{question_id}/suggestion", {
          params: { path: pair(attemptId, questionId), header: write(key) },
          body: facts,
        }),
      ),
    saveDiagnosis: (attemptId, questionId, body, key) =>
      unwrap(
        raw.POST("/api/v1/attempts/{attempt_id}/diagnoses/{question_id}", {
          params: { path: pair(attemptId, questionId), header: write(key) },
          body,
        }),
      ),
    saveDictation: (body, key) =>
      unwrap(raw.POST("/api/v1/listening/dictations", { params: { header: write(key) }, body })),
    recordActivity: (body, key) =>
      unwrap(raw.POST("/api/v1/activity", { params: { header: write(key) }, body })),
    listErrorPatterns: (query, cursor) =>
      unwrap(
        raw.GET("/api/v1/error-patterns", {
          params: {
            query: {
              tab: query.tab,
              ...(query.skill === undefined ? {} : { skill: query.skill }),
              ...(query.limit === undefined ? {} : { limit: query.limit }),
              ...(cursor === null ? {} : { cursor }),
            },
          },
        }),
      ),
    getErrorPattern: (patternId, cursor, limit) =>
      unwrap(
        raw.GET("/api/v1/error-patterns/{pattern_id}", {
          params: {
            path: { pattern_id: patternId },
            query: {
              ...(cursor === undefined || cursor === null ? {} : { cursor }),
              ...(limit === undefined ? {} : { limit }),
            },
          },
        }),
      ),
    setErrorPatternStatus: (patternId, status, key) =>
      unwrap(
        raw.POST("/api/v1/error-patterns/{pattern_id}/status", {
          params: { path: { pattern_id: patternId }, header: write(key) },
          body: { status },
        }),
      ),
    updateError: (errorId, body, key) =>
      unwrap(
        raw.PATCH("/api/v1/errors/{error_id}", {
          params: { path: { error_id: errorId }, header: write(key) },
          body,
        }),
      ),
    getErrorStats: (range, mode) =>
      unwrap(raw.GET("/api/v1/errors/stats", { params: { query: { range, mode } } })),
    getListeningLevel: () => unwrap(raw.GET("/api/v1/listening/level")),
    placeListeningLevel: (body, key) =>
      unwrap(raw.POST("/api/v1/listening/placement", { params: { header: write(key) }, body })),
    getListeningSuggested: (limit) =>
      unwrap(raw.GET("/api/v1/listening/suggested", { params: { query: { limit } } })),
  };
}
