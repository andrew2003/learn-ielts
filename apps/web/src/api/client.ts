import { createGatewayClient } from "@learn-ielts/api";
import type { IdentityComponents } from "@learn-ielts/api";

import { contentCalls } from "./content";
import { dailyCalls } from "./daily";
import type { DailyCalls } from "./daily";
import type { ContentCalls } from "./content";
import { grammarCalls } from "./grammar";
import type { GrammarCalls } from "./grammar";
import { learningCalls } from "./learning";
import type { LearningCalls } from "./learning";
import { practiceCalls } from "./practice";
import { syncCalls } from "./sync";
import type { SyncCalls } from "./sync";
import { profileCalls } from "./profile";
import type { ProfileCalls } from "./profile";
import type { PracticeCalls } from "./practice";
import { uuidv7 } from "./uuid";
import { unwrap } from "./unwrap";
import { vocabularyCalls } from "./vocabulary";
import { collocationCalls } from "./collocations";
import type { CollocationCalls } from "./collocations";
import type { VocabularyCalls } from "./vocabulary";

export type Session = IdentityComponents["schemas"]["Session"];
export type Me = IdentityComponents["schemas"]["Me"];
export type Device = IdentityComponents["schemas"]["Device"];
export type DeviceInfo = IdentityComponents["schemas"]["DeviceInfo"];

export interface DevicePage {
  items: Device[];
  next_cursor: string | null;
  has_more: boolean;
}

export interface OtpChallenge {
  challenge_id: string;
  expires_in: number;
  resend_after: number;
}

export interface ApiClientOptions {
  fetch?: typeof fetch;
  baseUrl?: string;
  appVersion: string;
  onSessionLost: () => void;
}

const WEB_REQUEST = "ielts-web";
const NO_REFRESH_PATHS = ["/api/v1/auth/otp", "/api/v1/auth/otp/verify", "/api/v1/auth/refresh"];

export interface ApiClient
  extends
    ContentCalls,
    PracticeCalls,
    LearningCalls,
    VocabularyCalls,
    CollocationCalls,
    GrammarCalls,
    ProfileCalls,
    DailyCalls,
    SyncCalls {
  requestOtp: (email: string, locale: "vi" | "en", key: string) => Promise<OtpChallenge>;
  verifyOtp: (
    input: { challengeId: string; code: string; device: DeviceInfo },
    key: string,
  ) => Promise<Session>;
  getMe: () => Promise<Me>;
  updateMe: (body: { locale?: "vi" | "en"; tz?: string }, key: string) => Promise<Me>;
  logout: (key: string) => Promise<void>;
  listDevices: (cursor: string | null) => Promise<DevicePage>;
  revokeDevice: (deviceId: string, key: string) => Promise<void>;
}

export function createApiClient(options: ApiClientOptions): ApiClient {
  const baseUrl = options.baseUrl ?? globalThis.location.origin;
  const send = options.fetch ?? ((request: Request) => globalThis.fetch(request));
  let refreshing: Promise<"ok" | "lost" | "failed"> | null = null;

  const refreshOnce = (): Promise<"ok" | "lost" | "failed"> => {
    refreshing ??= (async () => {
      try {
        const response = await send(
          new Request(`${baseUrl}/api/v1/auth/refresh`, {
            method: "POST",
            headers: {
              "X-Requested-With": WEB_REQUEST,
              "X-App-Version": options.appVersion,
              "Idempotency-Key": uuidv7(),
            },
          }),
        );
        if (response.ok) {
          return "ok";
        }
        return response.status === 401 || response.status === 403 ? "lost" : "failed";
      } finally {
        refreshing = null;
      }
    })();
    return refreshing;
  };

  const gatewayFetch: typeof fetch = async (input, init) => {
    const request = new Request(input, init);
    request.headers.set("X-Requested-With", WEB_REQUEST);
    request.headers.set("X-App-Version", options.appVersion);
    const again = request.clone();
    const response = await send(request);
    if (response.status !== 401 || NO_REFRESH_PATHS.includes(new URL(request.url).pathname)) {
      return response;
    }
    const outcome = await refreshOnce();
    if (outcome === "ok") {
      return send(again);
    }
    if (outcome === "lost") {
      options.onSessionLost();
    }
    return response;
  };

  const raw = createGatewayClient(baseUrl, { fetch: gatewayFetch });
  const write = (key: string) =>
    ({ "Idempotency-Key": key, "X-Requested-With": WEB_REQUEST }) as const;

  return {
    ...contentCalls(raw, write),
    ...practiceCalls(raw, write),
    ...learningCalls(raw, write),
    ...vocabularyCalls(raw, write),
    ...collocationCalls(raw, write),
    ...grammarCalls(raw, write),
    ...profileCalls(raw, write),
    ...dailyCalls(raw, write),
    ...syncCalls(raw, write),
    requestOtp: (email, locale, key) =>
      unwrap(
        raw.POST("/api/v1/auth/otp", {
          params: { header: write(key) },
          body: { email, locale },
        }),
      ),
    verifyOtp: ({ challengeId, code, device }, key) =>
      unwrap(
        raw.POST("/api/v1/auth/otp/verify", {
          params: { header: write(key) },
          body: { challenge_id: challengeId, code, device },
        }),
      ),
    getMe: () => unwrap(raw.GET("/api/v1/me")),
    updateMe: (body, key) =>
      unwrap(raw.PATCH("/api/v1/me", { params: { header: write(key) }, body })),
    logout: (key) => unwrap(raw.POST("/api/v1/auth/logout", { params: { header: write(key) } })),
    listDevices: (cursor) =>
      unwrap(
        raw.GET("/api/v1/me/devices", {
          params: { query: cursor === null ? {} : { cursor } },
        }),
      ),
    revokeDevice: (deviceId, key) =>
      unwrap(
        raw.DELETE("/api/v1/me/devices/{device_id}", {
          params: { path: { device_id: deviceId }, header: write(key) },
        }),
      ),
  };
}
