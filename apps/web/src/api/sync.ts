import type { LearningComponents, createGatewayClient } from "@learn-ielts/api";

import { NetworkError, toApiError } from "./errors";
import { unwrap } from "./unwrap";
import type { Card } from "./vocabulary";

type Schemas = LearningComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type SyncPack = Schemas["SyncPack"];
export type SyncPackTopic = SyncPack["grammar"][number];
export type OfflineExercise = Schemas["OfflineExercise"];
export type SyncOp = Schemas["SyncOp"];
export type SyncResult = Schemas["SyncResult"];
export interface SyncChanges {
  changes: Schemas["SyncChange"][];
  next: string;
  has_more: boolean;
}

export type PackReply = { status: "same" } | { status: "new"; pack: SyncPack; etag: string | null };

export interface SyncCalls {
  getSyncPack: (etag: string | null) => Promise<PackReply>;
  getSyncChanges: (since: string) => Promise<SyncChanges>;
  pushSyncChanges: (ops: SyncOp[], sentAt: string, key: string) => Promise<SyncResult>;
  /** Always the server's copy, also where `getCard` would answer from this device. */
  getServerCard: (cardId: string) => Promise<Card>;
}

export function syncCalls(raw: Raw, write: WriteHeaders): SyncCalls {
  return {
    getSyncPack: async (etag) => {
      const settled = await raw
        .GET("/api/v1/sync/pack", {
          params: { header: etag === null ? {} : { "If-None-Match": etag } },
        })
        .catch((cause: unknown) => {
          throw new NetworkError(cause);
        });
      // "Not modified" is an answer, not a failure.
      if (settled.response.status === 304) {
        return { status: "same" };
      }
      if (!settled.response.ok || settled.data === undefined) {
        throw toApiError(settled.response, settled.error);
      }
      return { status: "new", pack: settled.data, etag: settled.response.headers.get("ETag") };
    },
    getSyncChanges: (since) =>
      unwrap(raw.GET("/api/v1/sync/changes", { params: { query: { since } } })),
    pushSyncChanges: (ops, sentAt, key) =>
      unwrap(
        raw.POST("/api/v1/sync/changes", {
          params: { header: write(key) },
          body: { sent_at: sentAt, ops },
        }),
      ),
    getServerCard: (cardId) =>
      unwrap(raw.GET("/api/v1/cards/{card_id}", { params: { path: { card_id: cardId } } })),
  };
}
