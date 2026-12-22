import type { LearningComponents, createGatewayClient } from "@learn-ielts/api";

import { versioned } from "./profile";
import type { Versioned } from "./profile";
import { unwrap } from "./unwrap";

type Schemas = LearningComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type DailySession = Schemas["DailySession"];
export type DailyItem = Schemas["DailyItem"];
export type DailyItemKind = Schemas["DailyItemKind"];
export type DailyOp = Schemas["DailyOp"];
export type DailyProgress = Schemas["SaveDailyItemProgressRequest"];
export type StudyPlan = Schemas["StudyPlan"];
export type SaveStudyPlanRequest = Schemas["SaveStudyPlanRequest"];
export type GuidedSession = Schemas["GuidedSession"];
export type GuidedStep = Schemas["GuidedStep"];
export type GuidedUpdate = Schemas["UpdateGuidedSessionRequest"];

export interface DailyCalls {
  getDailySession: () => Promise<Versioned<DailySession>>;
  updateDailySession: (
    ops: DailyOp[],
    etag: string,
    key: string,
  ) => Promise<Versioned<DailySession>>;
  saveDailyItemProgress: (
    itemId: string,
    body: DailyProgress,
    key: string,
  ) => Promise<Versioned<DailySession>>;
  rebuildDailySession: (minutes: number, key: string) => Promise<Versioned<DailySession>>;
  getStudyPlan: () => Promise<StudyPlan>;
  saveStudyPlan: (body: SaveStudyPlanRequest, key: string) => Promise<StudyPlan>;
  startGuidedSession: (key: string) => Promise<Versioned<GuidedSession>>;
  getGuidedSession: (sessionId: string) => Promise<Versioned<GuidedSession>>;
  updateGuidedSession: (
    sessionId: string,
    body: GuidedUpdate,
    etag: string,
    key: string,
  ) => Promise<Versioned<GuidedSession>>;
}

export function dailyCalls(raw: Raw, write: WriteHeaders): DailyCalls {
  return {
    getDailySession: () => versioned(raw.GET("/api/v1/daily-session")),
    updateDailySession: (ops, etag, key) =>
      versioned(
        raw.PATCH("/api/v1/daily-session", {
          params: { header: { ...write(key), "If-Match": etag } },
          body: { ops },
        }),
      ),
    saveDailyItemProgress: (itemId, body, key) =>
      versioned(
        raw.POST("/api/v1/daily-session/items/{item_id}/progress", {
          params: { path: { item_id: itemId }, header: write(key) },
          body,
        }),
      ),
    rebuildDailySession: (minutes, key) =>
      versioned(
        raw.POST("/api/v1/daily-session/rebuild", {
          params: { header: write(key) },
          body: { minutes },
        }),
      ),
    getStudyPlan: () => unwrap(raw.GET("/api/v1/study-plan")),
    saveStudyPlan: (body, key) =>
      unwrap(raw.PUT("/api/v1/study-plan", { params: { header: write(key) }, body })),
    startGuidedSession: (key) =>
      versioned(
        raw.POST("/api/v1/guided-sessions", {
          params: { header: write(key) },
          body: { skill: "listening" },
        }),
      ),
    getGuidedSession: (sessionId) =>
      versioned(
        raw.GET("/api/v1/guided-sessions/{session_id}", {
          params: { path: { session_id: sessionId } },
        }),
      ),
    updateGuidedSession: (sessionId, body, etag, key) =>
      versioned(
        raw.PATCH("/api/v1/guided-sessions/{session_id}", {
          params: { path: { session_id: sessionId }, header: { ...write(key), "If-Match": etag } },
          body,
        }),
      ),
  };
}
