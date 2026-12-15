import type { PracticeComponents, createGatewayClient } from "@learn-ielts/api";

import { unwrap } from "./unwrap";

type Schemas = PracticeComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type AttemptStatus = Schemas["AttemptStatus"];
export type AttemptState = Schemas["AttemptState"];
export type AttemptCreated = Schemas["AttemptCreated"];
export type AttemptContent = Schemas["AttemptContent"];
export type AttemptClaimed = Schemas["AttemptClaimed"];
export type AttemptRules = Schemas["AttemptRules"];
export type CreateAttemptRequest = Schemas["CreateAttemptRequest"];
export type AttemptEventRequest = Schemas["AttemptEventRequest"];
export type HeartbeatResult = Schemas["HeartbeatResult"];
export type ResponseOp = Schemas["ResponseOp"];
export type ResponseValue = Schemas["ResponseValue"];
export type CurrentResponse = Schemas["CurrentResponse"];
export type RejectedOp = Schemas["RejectedOp"];
export type SaveResult = Schemas["SaveResult"];
export type Annotations = Schemas["Annotations"];
export type Annotation = Schemas["Annotation"];
export type SubmitResult = Schemas["SubmitResult"];
export type SubmitRequest = Schemas["SubmitRequest"];
export type AttemptResult = Schemas["AttemptResult"];
export type SyncResult = Schemas["SyncResult"];
export type RevealRequest = Schemas["RevealRequest"];
export type RevealResult = Schemas["RevealResult"];
export type RevealedQuestion = Schemas["RevealedQuestion"];
export type RevealPolicy = Schemas["RevealPolicy"];
export type PracticeInfo = Schemas["PracticeInfo"];
export type AttemptEventType = AttemptEventRequest["type"];

export interface SendOptions {
  /** Lets the browser finish the request while the page is closing. */
  keepalive?: boolean;
}

const WEB_REQUEST = "ielts-web" as const;
const webHeader = { "X-Requested-With": WEB_REQUEST } as const;

export interface PracticeCalls {
  createAttempt: (body: CreateAttemptRequest, key: string) => Promise<AttemptCreated>;
  getAttempt: (attemptId: string) => Promise<AttemptStatus>;
  getAttemptContent: (attemptId: string) => Promise<AttemptContent>;
  postAttemptEvent: (
    attemptId: string,
    body: AttemptEventRequest,
    options?: SendOptions,
  ) => Promise<AttemptStatus>;
  sendAttemptHeartbeat: (
    attemptId: string,
    body: { lease_token: string; audio_pos_ms?: number },
    options?: SendOptions,
  ) => Promise<HeartbeatResult>;
  leaveAttempt: (
    attemptId: string,
    leaseToken: string,
    key: string,
    options?: SendOptions,
  ) => Promise<void>;
  claimAttempt: (attemptId: string, deviceName: string, key: string) => Promise<AttemptClaimed>;
  saveAttemptResponses: (
    attemptId: string,
    body: { lease_token: string; ops: ResponseOp[] },
    key: string,
    options?: SendOptions,
  ) => Promise<SaveResult>;
  getAttemptAnnotations: (attemptId: string) => Promise<Annotations>;
  putAttemptAnnotations: (
    attemptId: string,
    body: { lease_token: string; version: number; items: Annotation[] },
    key: string,
    options?: SendOptions,
  ) => Promise<Annotations>;
  submitAttempt: (attemptId: string, body: SubmitRequest, key: string) => Promise<SubmitResult>;
  getAttemptResult: (attemptId: string) => Promise<AttemptResult>;
  revealAttemptAnswers: (
    attemptId: string,
    body: RevealRequest,
    key: string,
  ) => Promise<RevealResult>;
  syncAttempts: (
    items: { attempt_id: string; ops: ResponseOp[] }[],
    key: string,
  ) => Promise<SyncResult>;
}

export function practiceCalls(raw: Raw, write: WriteHeaders): PracticeCalls {
  const path = (attemptId: string) => ({ attempt_id: attemptId });
  const keep = (options: SendOptions | undefined) =>
    options?.keepalive === true ? { keepalive: true } : {};
  return {
    createAttempt: (body, key) =>
      unwrap(raw.POST("/api/v1/attempts", { params: { header: write(key) }, body })),
    getAttempt: (attemptId) =>
      unwrap(raw.GET("/api/v1/attempts/{attempt_id}", { params: { path: path(attemptId) } })),
    getAttemptContent: (attemptId) =>
      unwrap(
        raw.GET("/api/v1/attempts/{attempt_id}/content", { params: { path: path(attemptId) } }),
      ),
    postAttemptEvent: (attemptId, body, options) =>
      unwrap(
        raw.POST("/api/v1/attempts/{attempt_id}/events", {
          params: { path: path(attemptId), header: webHeader },
          body,
          ...keep(options),
        }),
      ),
    sendAttemptHeartbeat: (attemptId, body, options) =>
      unwrap(
        raw.POST("/api/v1/attempts/{attempt_id}/heartbeat", {
          params: { path: path(attemptId), header: webHeader },
          body,
          ...keep(options),
        }),
      ),
    leaveAttempt: (attemptId, leaseToken, key, options) =>
      unwrap(
        raw.POST("/api/v1/attempts/{attempt_id}/leave", {
          params: { path: path(attemptId), header: write(key) },
          body: { lease_token: leaseToken },
          ...keep(options),
        }),
      ),
    claimAttempt: (attemptId, deviceName, key) =>
      unwrap(
        raw.POST("/api/v1/attempts/{attempt_id}/claim", {
          params: { path: path(attemptId), header: write(key) },
          body: { device_name: deviceName },
        }),
      ),
    saveAttemptResponses: (attemptId, body, key, options) =>
      unwrap(
        raw.PATCH("/api/v1/attempts/{attempt_id}/responses", {
          params: { path: path(attemptId), header: write(key) },
          body,
          ...keep(options),
        }),
      ),
    getAttemptAnnotations: (attemptId) =>
      unwrap(
        raw.GET("/api/v1/attempts/{attempt_id}/annotations", {
          params: { path: path(attemptId) },
        }),
      ),
    putAttemptAnnotations: (attemptId, body, key, options) =>
      unwrap(
        raw.PUT("/api/v1/attempts/{attempt_id}/annotations", {
          params: { path: path(attemptId), header: write(key) },
          body,
          ...keep(options),
        }),
      ),
    submitAttempt: (attemptId, body, key) =>
      unwrap(
        raw.POST("/api/v1/attempts/{attempt_id}/submit", {
          params: { path: path(attemptId), header: write(key) },
          body,
        }),
      ),
    getAttemptResult: (attemptId) =>
      unwrap(
        raw.GET("/api/v1/attempts/{attempt_id}/result", { params: { path: path(attemptId) } }),
      ),
    revealAttemptAnswers: (attemptId, body, key) =>
      unwrap(
        raw.POST("/api/v1/attempts/{attempt_id}/reveal", {
          params: { path: path(attemptId), header: write(key) },
          body,
        }),
      ),
    syncAttempts: (items, key) =>
      unwrap(
        raw.POST("/api/v1/sync/attempts", { params: { header: write(key) }, body: { items } }),
      ),
  };
}
