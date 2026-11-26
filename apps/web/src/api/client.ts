import { createGatewayClient } from "@learn-ielts/api";
import type { IdentityComponents } from "@learn-ielts/api";

import { ApiError, NetworkError, toApiError } from "./errors";
import { uuidv7 } from "./uuid";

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

export interface ApiClient {
  requestOtp: (email: string, locale: "vi" | "en", key: string) => Promise<OtpChallenge>;
  verifyOtp: (
    input: { challengeId: string; code: string; device: DeviceInfo },
    key: string,
  ) => Promise<Session>;
  getMe: () => Promise<Me>;
  updateMe: (body: { locale: "vi" | "en" }, key: string) => Promise<Me>;
  logout: (key: string) => Promise<void>;
  listDevices: (cursor: string | null) => Promise<DevicePage>;
  revokeDevice: (deviceId: string, key: string) => Promise<void>;
}

interface Settled<T> {
  data?: T;
  error?: unknown;
  response: Response;
}

async function unwrap<T>(pending: Promise<Settled<T>>): Promise<T> {
  let settled: Settled<T>;
  try {
    settled = await pending;
  } catch (cause) {
    if (cause instanceof ApiError) {
      throw cause;
    }
    throw new NetworkError(cause);
  }
  if (settled.response.ok) {
    return settled.data as T;
  }
  throw toApiError(settled.response, settled.error);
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
