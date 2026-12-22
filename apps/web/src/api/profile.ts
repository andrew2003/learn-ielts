import type { IdentityComponents, createGatewayClient } from "@learn-ielts/api";

import { toApiError } from "./errors";
import { NetworkError } from "./errors";

type Schemas = IdentityComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type Profile = Schemas["Profile"];
export type ProfileInput = Schemas["ProfileInput"];
export type BandSetInput = Schemas["BandSetInput"];
export type AccountSettings = Schemas["Settings"];
export type SettingsInput = Schemas["SettingsInput"];

/** A read with the ETag the server sent, to use as `If-Match` on the next write. */
export interface Versioned<T> {
  data: T;
  etag: string | null;
}

export interface ProfileCalls {
  getProfile: () => Promise<Versioned<Profile>>;
  saveProfile: (
    body: ProfileInput,
    etag: string | null,
    key: string,
  ) => Promise<Versioned<Profile>>;
  getSettings: () => Promise<Versioned<AccountSettings>>;
  updateSettings: (patch: SettingsInput, key: string) => Promise<AccountSettings>;
}

interface Settled<T> {
  data?: T;
  error?: unknown;
  response: Response;
}

export async function versioned<T>(pending: Promise<Settled<T>>): Promise<Versioned<T>> {
  let settled: Settled<T>;
  try {
    settled = await pending;
  } catch (cause) {
    throw new NetworkError(cause);
  }
  if (!settled.response.ok) {
    throw toApiError(settled.response, settled.error);
  }
  return { data: settled.data as T, etag: settled.response.headers.get("ETag") };
}

export function profileCalls(raw: Raw, write: WriteHeaders): ProfileCalls {
  return {
    getProfile: () => versioned(raw.GET("/api/v1/me/profile")),
    saveProfile: (body, etag, key) =>
      versioned(
        raw.PUT("/api/v1/me/profile", {
          params: { header: { ...write(key), ...(etag === null ? {} : { "If-Match": etag }) } },
          body,
        }),
      ),
    getSettings: () => versioned(raw.GET("/api/v1/me/settings")),
    updateSettings: async (patch, key) =>
      (
        await versioned(
          raw.PATCH("/api/v1/me/settings", { params: { header: write(key) }, body: patch }),
        )
      ).data,
  };
}
