import type { IdentityComponents } from "@learn-ielts/api";

import { FakeContent } from "./fake-content";
import { FakeDaily } from "./fake-daily";
import { FakeCollocations } from "./fake-collocations";
import { FakeGrammar } from "./fake-grammar";
import { FakeIdentity } from "./fake-identity";
import { FakeLearning } from "./fake-learning";
import { FakePractice } from "./fake-practice";
import { FakeSyncServer } from "./fake-sync";
import { FakeVocabulary } from "./fake-vocabulary";

type Schemas = IdentityComponents["schemas"];
type Me = Schemas["Me"];
type Device = Schemas["Device"];
type Session = Schemas["Session"];
type Problem = Schemas["Problem"];

export const RIGHT_CODE = "123456";

export type Outcome =
  | "ok"
  | "network"
  /** The server does the work and the answer never arrives. */
  | "reply_lost"
  | {
      status: number;
      code: string;
      retryAfter?: number;
      traceId?: string;
      errors?: { field: string; code: string }[];
    };

export interface RecordedCall {
  method: string;
  path: string;
  headers: Headers;
  body: unknown;
  key: string | null;
  query: string;
}

export interface FakeGatewayOptions {
  me?: Me;
  devices?: Device[];
  pageSize?: number;
  signedIn?: boolean;
}

export const DEFAULT_ME: Me = {
  id: "0192f3c0-0000-7000-8000-000000000001",
  email: "me@example.test",
  display_name: "Mai",
  roles: ["learner"],
  groups: [],
  tz: "Asia/Ho_Chi_Minh",
  locale: "en",
};

export function makeDevice(index: number, overrides: Partial<Device> = {}): Device {
  return {
    id: `0192f3c0-0000-7000-8000-0000000001${String(index).padStart(2, "0")}`,
    name: `Chrome on Linux ${String(index)}`,
    platform: "web",
    app_version: "0.1.0",
    last_used_at: "2026-11-26T01:30:00Z",
    created_at: "2026-11-20T01:30:00Z",
    current: false,
    ...overrides,
  };
}

function problem(
  status: number,
  code: string,
  traceId = "0192f3c0-0000-7000-8000-00000000abcd",
): Problem {
  return { type: "about:blank", title: code, status, code, trace_id: traceId };
}

/** An in-memory gateway that answers like the identity contract; its types come from the contract. */
export class FakeGateway {
  readonly calls: RecordedCall[] = [];
  readonly keys: string[] = [];
  readonly content = new FakeContent();
  readonly practice = new FakePractice();
  readonly learning = new FakeLearning();
  readonly vocabulary = new FakeVocabulary();
  readonly collocations = new FakeCollocations();
  readonly grammar = new FakeGrammar();
  readonly identity = new FakeIdentity();
  readonly daily = new FakeDaily();
  readonly sync = new FakeSyncServer(this.vocabulary);
  me: Me;
  devices: Device[];
  signedIn: boolean;
  accessValid: boolean;
  refreshValid = true;
  private hasRefreshCookie: boolean;
  delayMs = 0;
  /** Every request fails like a cut network. */
  offline = false;
  private readonly pageSize: number;
  private readonly scripts = new Map<string, Outcome[]>();
  private readonly replays = new Map<
    string,
    { status: number; body: unknown; headers: Record<string, string> }
  >();
  private otpCounter = 0;
  private readonly delays = new Map<string, number[]>();

  constructor(options: FakeGatewayOptions = {}) {
    this.me = options.me ?? DEFAULT_ME;
    this.devices = options.devices ?? [makeDevice(1, { current: true })];
    this.pageSize = options.pageSize ?? 20;
    this.signedIn = options.signedIn ?? false;
    this.accessValid = this.signedIn;
    this.hasRefreshCookie = this.signedIn;
  }

  /** Queue outcomes for an endpoint, for example `script("POST /api/v1/auth/otp/verify", "network")`. */
  script(endpoint: string, ...outcomes: Outcome[]): void {
    this.scripts.set(endpoint, [...(this.scripts.get(endpoint) ?? []), ...outcomes]);
  }

  /** Delay the next answers of an endpoint, one value in milliseconds per call. */
  delayNext(endpoint: string, ...milliseconds: number[]): void {
    this.delays.set(endpoint, [...(this.delays.get(endpoint) ?? []), ...milliseconds]);
  }

  count(endpoint: string): number {
    return this.calls.filter((call) => `${call.method} ${call.path}` === endpoint).length;
  }

  expireAccess(): void {
    this.accessValid = false;
  }

  readonly fetch: typeof fetch = async (input, init) => {
    const request = new Request(input, init);
    const url = new URL(request.url);
    const method = request.method;
    if (this.offline) {
      throw new TypeError("Failed to fetch");
    }
    const text = await request.clone().text();
    const body: unknown = text === "" ? null : JSON.parse(text);
    const key = request.headers.get("Idempotency-Key");
    this.calls.push({
      method,
      path: url.pathname,
      headers: request.headers,
      body,
      key,
      query: url.search,
    });

    const endpoint = `${method} ${url.pathname}`;
    const wait = this.delays.get(endpoint)?.shift() ?? this.delayMs;
    if (wait > 0) {
      await new Promise((resolve) => setTimeout(resolve, wait));
    }
    const isWrite = method !== "GET";
    const keyless = /\/attempts\/[^/]+\/(events|heartbeat)$/.test(url.pathname);
    if (isWrite) {
      if (request.headers.get("X-Requested-With") !== "ielts-web") {
        return this.fail(400, "BAD_REQUEST");
      }
    }
    if (isWrite && !keyless) {
      if (
        key === null ||
        !/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(key)
      ) {
        return this.fail(400, "BAD_REQUEST");
      }
      this.keys.push(key);
      const replay = this.replays.get(`${endpoint} ${key}`);
      if (replay !== undefined) {
        return this.respond(replay.status, replay.body, replay.headers);
      }
    }

    const scripted = this.scripts.get(endpoint)?.shift();
    if (scripted === "network") {
      throw new TypeError("Failed to fetch");
    }
    const response =
      scripted !== undefined && scripted !== "ok" && scripted !== "reply_lost"
        ? this.failWith(scripted)
        : this.handle(endpoint, url, body, request.headers);
    if (scripted === "reply_lost") {
      throw new TypeError("Failed to fetch");
    }
    if (
      isWrite &&
      !keyless &&
      key !== null &&
      response.status !== 401 &&
      response.status !== 429 &&
      response.status < 500
    ) {
      const copy = response.clone();
      const parsed: unknown = (await copy.text()) === "" ? null : await response.clone().json();
      this.replays.set(`${endpoint} ${key}`, {
        status: response.status,
        body: parsed,
        headers: Object.fromEntries(response.headers.entries()),
      });
    }
    return response;
  };

  private respond(status: number, body: unknown, headers: Record<string, string> = {}): Response {
    const init = { status, headers: { ...headers } };
    if (body === null || status === 204) {
      return new Response(null, init);
    }
    return new Response(JSON.stringify(body), {
      ...init,
      headers: {
        "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
        ...headers,
      },
    });
  }

  private fail(status: number, code: string, headers: Record<string, string> = {}): Response {
    return this.respond(status, problem(status, code), headers);
  }

  private failWith(outcome: Exclude<Outcome, "ok" | "network" | "reply_lost">): Response {
    return this.respond(
      outcome.status,
      {
        ...problem(outcome.status, outcome.code, outcome.traceId),
        ...(outcome.errors === undefined ? {} : { errors: outcome.errors }),
      },
      outcome.retryAfter === undefined ? {} : { "Retry-After": String(outcome.retryAfter) },
    );
  }

  private authed(): Response | null {
    return this.signedIn && this.accessValid ? null : this.fail(401, "UNAUTHENTICATED");
  }

  private session(): Session {
    return {
      session_id: "0192f3c0-0000-7000-8000-0000000000aa",
      device_id: this.devices[0]?.id ?? "0192f3c0-0000-7000-8000-0000000000bb",
      access_expires_at: "2026-11-26T02:00:00Z",
      user: this.me,
    };
  }

  private handle(endpoint: string, url: URL, body: unknown, headers: Headers): Response {
    switch (endpoint) {
      case "POST /api/v1/auth/otp": {
        const email = (body as { email?: unknown } | null)?.email;
        if (typeof email !== "string" || !email.includes("@")) {
          return this.fail(422, "VALIDATION_FAILED");
        }
        this.otpCounter += 1;
        return this.respond(202, {
          challenge_id: `0192f3c0-0000-7000-8000-00000000c${String(this.otpCounter).padStart(3, "0")}`,
          expires_in: 600,
          resend_after: 60,
        });
      }
      case "POST /api/v1/auth/otp/verify": {
        const code = (body as { code?: unknown } | null)?.code;
        if (typeof code !== "string" || !/^[0-9]{6}$/.test(code)) {
          return this.fail(422, "VALIDATION_FAILED");
        }
        if (code !== RIGHT_CODE) {
          return this.fail(422, "OTP_INVALID");
        }
        this.signedIn = true;
        this.accessValid = true;
        this.hasRefreshCookie = true;
        return this.respond(200, this.session());
      }
      case "POST /api/v1/auth/refresh":
        if (!this.refreshValid || !this.hasRefreshCookie) {
          return this.fail(401, "UNAUTHENTICATED");
        }
        this.accessValid = true;
        this.signedIn = true;
        return this.respond(200, this.session());
      case "POST /api/v1/auth/logout": {
        const denied = this.authed();
        if (denied !== null) {
          return denied;
        }
        this.signedIn = false;
        this.accessValid = false;
        this.hasRefreshCookie = false;
        return this.respond(204, null);
      }
      case "GET /api/v1/me":
        return this.authed() ?? this.respond(200, this.me);
      case "PATCH /api/v1/me": {
        const denied = this.authed();
        if (denied !== null) {
          return denied;
        }
        const patch = (body ?? {}) as { locale?: unknown; tz?: unknown };
        if (patch.locale !== undefined && patch.locale !== "vi" && patch.locale !== "en") {
          return this.fail(422, "VALIDATION_FAILED");
        }
        if (patch.tz !== undefined && typeof patch.tz !== "string") {
          return this.fail(422, "VALIDATION_FAILED");
        }
        this.me = {
          ...this.me,
          ...(patch.locale === undefined ? {} : { locale: patch.locale }),
          ...(patch.tz === undefined ? {} : { tz: patch.tz }),
        };
        return this.respond(200, this.me);
      }
      case "GET /api/v1/me/devices": {
        const denied = this.authed();
        if (denied !== null) {
          return denied;
        }
        const start = Number(url.searchParams.get("cursor") ?? "0");
        const items = this.devices.slice(start, start + this.pageSize);
        const end = start + items.length;
        const hasMore = end < this.devices.length;
        return this.respond(200, {
          items,
          next_cursor: hasMore ? String(end) : null,
          has_more: hasMore,
        });
      }
      case "GET /api/v1/me/profile":
      case "PUT /api/v1/me/profile":
      case "GET /api/v1/me/settings":
      case "PATCH /api/v1/me/settings": {
        const denied = this.authed();
        if (denied !== null) {
          return denied;
        }
        return (
          this.identity.handle(endpoint.split(" ")[0] ?? "GET", url.pathname, body, headers) ??
          this.fail(404, "NOT_FOUND")
        );
      }
      default: {
        if (url.pathname.startsWith("/api/v1/") && !url.pathname.startsWith("/api/v1/me/")) {
          const denied = this.authed();
          if (denied !== null) {
            return denied;
          }
          const grammarAnswer = this.grammar.handle(endpoint.split(" ")[0] ?? "GET", url, body);
          if (grammarAnswer !== null) {
            return grammarAnswer;
          }
          const collocationAnswer = this.collocations.handle(
            endpoint.split(" ")[0] ?? "GET",
            url,
            body,
          );
          if (collocationAnswer !== null) {
            return collocationAnswer;
          }
          const syncAnswer = this.sync.handle(endpoint.split(" ")[0] ?? "GET", url, body, headers);
          if (syncAnswer !== null) {
            return syncAnswer;
          }
          const vocabularyAnswer = this.vocabulary.handle(
            endpoint.split(" ")[0] ?? "GET",
            url,
            body,
          );
          if (vocabularyAnswer !== null) {
            return vocabularyAnswer;
          }
          const dailyAnswer = this.daily.handle(
            endpoint.split(" ")[0] ?? "GET",
            url,
            body,
            headers,
          );
          if (dailyAnswer !== null) {
            return dailyAnswer;
          }
          const learningAnswer = this.learning.handle(endpoint.split(" ")[0] ?? "GET", url, body);
          if (learningAnswer !== null) {
            return learningAnswer;
          }
          const practiceAnswer = this.practice.handle(
            endpoint.split(" ")[0] ?? "GET",
            url,
            body,
            this.me.id,
          );
          if (practiceAnswer !== null) {
            return practiceAnswer;
          }
          const answer = this.content.handle(
            endpoint.split(" ")[0] ?? "GET",
            url,
            body,
            this.me.id,
            headers,
          );
          if (answer !== null) {
            return answer;
          }
        }
        const revoke = /^DELETE \/api\/v1\/me\/devices\/([^/]+)$/.exec(endpoint);
        if (revoke !== null) {
          const denied = this.authed();
          if (denied !== null) {
            return denied;
          }
          const found = this.devices.find((device) => device.id === revoke[1]);
          if (found === undefined) {
            return this.fail(404, "NOT_FOUND");
          }
          this.devices = this.devices.filter((device) => device.id !== found.id);
          if (found.current) {
            this.signedIn = false;
            this.accessValid = false;
            this.hasRefreshCookie = false;
          }
          return this.respond(204, null);
        }
        return this.fail(404, "NOT_FOUND");
      }
    }
  }
}
