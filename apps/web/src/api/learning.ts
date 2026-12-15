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
  };
}
