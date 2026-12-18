import type { IdentityComponents } from "@learn-ielts/api";

import { problemBody } from "./fake-content";

type Schemas = IdentityComponents["schemas"];
export type FakeProfile = Schemas["Profile"];
export type FakeSettings = Schemas["Settings"];

export const DEFAULT_PROFILE: FakeProfile = {
  current_band: { overall: null, listening: null, reading: null, writing: null, speaking: null },
  target_band: { overall: null, listening: null, reading: null, writing: null, speaking: null },
  exam_date: null,
  weakest_skill: null,
  minutes_per_day: 20,
  days_per_week: 5,
  onboarding_done: false,
  defaults_used: ["minutes_per_day", "days_per_week"],
};

export const DEFAULT_SETTINGS: FakeSettings = {
  explain_lang: "vi",
  reminder_time: null,
  theme: "system",
  font_scale: 100,
  shortcuts: true,
  diagnose_limit: 5,
  transcript_after_replays: 2,
  dictation_level: "auto",
  voice_id: null,
};

function reply(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
      ...headers,
    },
  });
}

const problem = (status: number, code: string, errors?: { field: string; code: string }[]) =>
  reply(status, problemBody({ status, code, ...(errors === undefined ? {} : { errors }) }));

const BAND_KEYS = ["overall", "listening", "reading", "writing", "speaking"] as const;

/** Profile and settings of the fake server, following the identity contract. */
export class FakeIdentity {
  profile: FakeProfile = structuredClone(DEFAULT_PROFILE);
  settings: FakeSettings = structuredClone(DEFAULT_SETTINGS);
  profileVersion = 0;
  settingsVersion = 0;
  /** The next profile read or write answers this status. */
  profileStatus: number | null = null;
  /** The next profile write answers 412 this many times. */
  conflicts = 0;
  /** The next settings write answers this status. */
  settingsWriteStatus: number | null = null;
  readonly profileWrites: { body: Record<string, unknown>; ifMatch: string | null }[] = [];
  readonly settingsWrites: Record<string, unknown>[] = [];

  /** Existing screens meet a server with no profile routes; tests of this part turn them on. */
  served = false;

  handle(method: string, path: string, body: unknown, headers: Headers): Response | null {
    const input = (body ?? {}) as Record<string, unknown>;
    if (!this.served) {
      return null;
    }
    if (path === "/api/v1/me/profile") {
      if (this.profileStatus !== null && method === "GET") {
        return problem(this.profileStatus, "INTERNAL");
      }
      return method === "GET" ? this.readProfile() : this.saveProfile(input, headers);
    }
    if (path === "/api/v1/me/settings") {
      return method === "GET" ? this.readSettings() : this.patchSettings(input);
    }
    return null;
  }

  private etag(version: number): Record<string, string> {
    return { ETag: `W/"${String(version)}"` };
  }

  private readProfile(): Response {
    return reply(200, this.profile, this.etag(this.profileVersion));
  }

  private readSettings(): Response {
    return reply(200, this.settings, this.etag(this.settingsVersion));
  }

  private saveProfile(input: Record<string, unknown>, headers: Headers): Response {
    const ifMatch = headers.get("If-Match");
    this.profileWrites.push({ body: input, ifMatch });
    if (this.conflicts > 0) {
      this.conflicts -= 1;
      this.profileVersion += 1;
      return problem(412, "PRECONDITION_FAILED");
    }
    const exam = input["exam_date"];
    if (typeof exam === "string" && (exam < "2020-01-01" || exam > "2100-12-31")) {
      return problem(422, "VALIDATION_FAILED", [{ field: "exam_date", code: "OUT_OF_RANGE" }]);
    }
    const bands = (key: "current_band" | "target_band") => {
      const given = (input[key] ?? {}) as Record<string, number | null>;
      return Object.fromEntries(
        BAND_KEYS.map((name) => [name, given[name] ?? null]),
      ) as FakeProfile["current_band"];
    };
    const minutes = input["minutes_per_day"];
    const days = input["days_per_week"];
    this.profile = {
      current_band: bands("current_band"),
      target_band: bands("target_band"),
      exam_date: typeof exam === "string" ? exam : null,
      weakest_skill: (input["weakest_skill"] as FakeProfile["weakest_skill"] | undefined) ?? null,
      minutes_per_day: typeof minutes === "number" ? minutes : 20,
      days_per_week: typeof days === "number" ? days : 5,
      onboarding_done: input["onboarding_done"] === true,
      defaults_used: [
        ...(typeof minutes === "number" ? [] : ["minutes_per_day"]),
        ...(typeof days === "number" ? [] : ["days_per_week"]),
      ],
    };
    this.profileVersion += 1;
    return reply(200, this.profile, this.etag(this.profileVersion));
  }

  private patchSettings(input: Record<string, unknown>): Response {
    this.settingsWrites.push(input);
    if (this.settingsWriteStatus !== null) {
      const status = this.settingsWriteStatus;
      this.settingsWriteStatus = null;
      return problem(status, status === 422 ? "VALIDATION_FAILED" : "INTERNAL");
    }
    this.settings = { ...this.settings, ...input };
    this.settingsVersion += 1;
    return reply(200, this.settings, this.etag(this.settingsVersion));
  }
}
