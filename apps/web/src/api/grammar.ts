import type { LearningComponents, createGatewayClient } from "@learn-ielts/api";

import { unwrap } from "./unwrap";

type Schemas = LearningComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type GrammarToday = Schemas["GrammarToday"];
export type GrammarTodayItem = Schemas["GrammarTodayItem"];
export type GrammarTopicSummary = Schemas["GrammarTopicSummary"];
export type GrammarLesson = Schemas["GrammarLesson"];
export type GrammarExercise = Schemas["GrammarExercise"];
export type GrammarAnswer = Schemas["GrammarAnswer"];
export type GrammarAnswerValue = Schemas["GrammarAnswerValue"];
export type GrammarSession = Schemas["GrammarSession"];
export type GrammarSessionMode = Schemas["GrammarSessionMode"];
export type GrammarSearchResult = Schemas["GrammarSearchResult"];
export type SentenceFeedback = Schemas["SentenceFeedback"];
export type PlanReason = Schemas["PlanReason"];
export type LessonStep = Schemas["LessonStep"];
export type ExerciseKind = Schemas["ExerciseKind"];
export type MasteryLevel = Schemas["MasteryLevel"];
export type ContentOrigin = Schemas["ContentOrigin"];
export type TopicOrderMode = Schemas["TopicOrderMode"];
export type LocalizedText = Schemas["LocalizedText"];
export type GrammarPlacement = Schemas["GrammarPlacement"];
export type GrammarPlacementResult = Schemas["GrammarPlacementResult"];
export type PlaceGrammarLevelRequest = Schemas["PlaceGrammarLevelRequest"];
export type ReportGrammarExerciseRequest = Schemas["ReportGrammarExerciseRequest"];
export type GrammarReportReason = ReportGrammarExerciseRequest["reason"];

export interface GrammarOrder {
  mode: TopicOrderMode;
  topic_codes: string[];
}

export interface GrammarTopicList {
  order_mode: TopicOrderMode;
  items: GrammarTopicSummary[];
}

export interface GrammarCalls {
  getGrammarToday: () => Promise<GrammarToday>;
  listGrammarTopics: () => Promise<GrammarTopicList>;
  setGrammarOrder: (
    body: { mode: TopicOrderMode; topic_codes?: string[] },
    key: string,
  ) => Promise<GrammarOrder>;
  getGrammarLesson: (topicCode: string) => Promise<GrammarLesson>;
  startGrammarSession: (
    body: { topic_code: string; mode: GrammarSessionMode },
    key: string,
  ) => Promise<GrammarSession>;
  getGrammarSession: (sessionId: string) => Promise<GrammarSession>;
  updateGrammarSession: (
    sessionId: string,
    body: { step?: LessonStep; finished?: boolean },
    key: string,
  ) => Promise<GrammarSession>;
  answerGrammarExercise: (
    sessionId: string,
    body: { op_id: string; exercise_id: string; value: GrammarAnswerValue },
    key: string,
  ) => Promise<GrammarAnswer>;
  disputeGrammarFeedback: (answerId: string, key: string) => Promise<void>;
  withdrawGrammarDispute: (answerId: string, key: string) => Promise<void>;
  reportGrammarExercise: (
    exerciseId: string,
    body: ReportGrammarExerciseRequest,
    key: string,
  ) => Promise<void>;
  searchGrammar: (q: string) => Promise<GrammarSearchResult>;
  getGrammarPlacement: () => Promise<GrammarPlacement>;
  placeGrammarLevel: (
    body: PlaceGrammarLevelRequest,
    key: string,
  ) => Promise<GrammarPlacementResult>;
}

export function grammarCalls(raw: Raw, write: WriteHeaders): GrammarCalls {
  const session = (sessionId: string) => ({ session_id: sessionId });
  const answer = (answerId: string) => ({ answer_id: answerId });
  return {
    getGrammarToday: () => unwrap(raw.GET("/api/v1/grammar/today")),
    listGrammarTopics: () => unwrap(raw.GET("/api/v1/grammar/topics")),
    setGrammarOrder: (body, key) =>
      unwrap(raw.PUT("/api/v1/grammar/order", { params: { header: write(key) }, body })),
    getGrammarLesson: (topicCode) =>
      unwrap(
        raw.GET("/api/v1/grammar/topics/{topic_code}/lesson", {
          params: { path: { topic_code: topicCode } },
        }),
      ),
    startGrammarSession: (body, key) =>
      unwrap(raw.POST("/api/v1/grammar/sessions", { params: { header: write(key) }, body })),
    getGrammarSession: (sessionId) =>
      unwrap(
        raw.GET("/api/v1/grammar/sessions/{session_id}", {
          params: { path: session(sessionId) },
        }),
      ),
    updateGrammarSession: (sessionId, body, key) =>
      unwrap(
        raw.PATCH("/api/v1/grammar/sessions/{session_id}", {
          params: { path: session(sessionId), header: write(key) },
          body,
        }),
      ),
    answerGrammarExercise: (sessionId, body, key) =>
      unwrap(
        raw.POST("/api/v1/grammar/sessions/{session_id}/answers", {
          params: { path: session(sessionId), header: write(key) },
          body,
        }),
      ),
    disputeGrammarFeedback: (answerId, key) =>
      unwrap(
        raw.POST("/api/v1/grammar/answers/{answer_id}/dispute", {
          params: { path: answer(answerId), header: write(key) },
        }),
      ),
    withdrawGrammarDispute: (answerId, key) =>
      unwrap(
        raw.DELETE("/api/v1/grammar/answers/{answer_id}/dispute", {
          params: { path: answer(answerId), header: write(key) },
        }),
      ),
    reportGrammarExercise: (exerciseId, body, key) =>
      unwrap(
        raw.POST("/api/v1/grammar/exercises/{exercise_id}/report", {
          params: { path: { exercise_id: exerciseId }, header: write(key) },
          body,
        }),
      ),
    searchGrammar: (q) => unwrap(raw.GET("/api/v1/grammar/search", { params: { query: { q } } })),
    getGrammarPlacement: () => unwrap(raw.GET("/api/v1/grammar/placement")),
    placeGrammarLevel: (body, key) =>
      unwrap(raw.POST("/api/v1/grammar/placement", { params: { header: write(key) }, body })),
  };
}
