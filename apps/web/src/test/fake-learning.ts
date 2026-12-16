import type { LearningComponents } from "@learn-ielts/api";

import { problemBody } from "./fake-content";

type Schemas = LearningComponents["schemas"];

export type FakeDiagnosisPrompt = Schemas["DiagnosisPrompt"];
export type FakeQueue = Schemas["DiagnosisQueue"];
export type FakeTranscript = Schemas["SectionTranscript"];
type SuggestionBody = Schemas["CauseSuggestion"];

const ID = "0192e1b4-2a6d-7c80-8f44-";
export const diagQuestionId = (n: number) => `${ID}6b7a9c0d${String(n).padStart(4, "0")}`;
export const sentenceId = (n: number) => `${ID}6b7a9c0e${String(n).padStart(4, "0")}`;
export const SECTION_ID = `${ID}6b7a9c0f0001`;
export const patternId = (n: number) => `${ID}6b7a9c1a${String(n).padStart(4, "0")}`;
export const errorId = (n: number) => `${ID}6b7a9c1b${String(n).padStart(4, "0")}`;

export type FakePattern = Schemas["ErrorPatternSummary"];
export type FakeError = Schemas["ErrorInstance"];
export type FakeStats = Schemas["ErrorStats"];

export function makePattern(n: number, overrides: Partial<FakePattern> = {}): FakePattern {
  return {
    id: patternId(n),
    skill: "listening",
    code: "FORM_COMPLETION",
    cause: "SPELLING",
    count_7d: 4,
    priority: 820,
    reasons: ["REPEATED", "RECENT"],
    status: "fixing",
    suggest_fixed: false,
    last_seen_at: "2026-12-14T09:30:00Z",
    ...overrides,
  };
}

export function makeError(
  n: number,
  pattern: string,
  overrides: Partial<FakeError> = {},
): FakeError {
  return {
    id: errorId(n),
    pattern_id: pattern,
    skill: "listening",
    attempt_id: `${ID}6b7a9c0d0101`,
    question_id: diagQuestionId(n),
    question_number: n,
    part: 1,
    section_id: SECTION_ID,
    question_type: "form_completion",
    mode: "practice",
    cause: "SPELLING",
    suggested_cause: "SPELLING",
    cause_by: "system",
    code: null,
    excluded_reason: null,
    disputed: false,
    removed_reason: null,
    occurred_at: "2026-12-14T09:30:00Z",
    answers_locked: false,
    given: "ten",
    correct: ["nine"],
    ...overrides,
  };
}

export const EXAMPLE_STATS: FakeStats = {
  range: "30d",
  mode: "all",
  from: "2026-11-15T00:00:00Z",
  to: "2026-12-14T09:30:00Z",
  enough_data: true,
  min_answers: 30,
  totals: { answered: 120, wrong: 30, rate_per_100: 25.0 },
  previous: { answered: 100, wrong: 35, rate_per_100: 35.0 },
  by_skill: [
    { skill: "listening", answered: 120, wrong: 30, rate_per_100: 25.0 },
    { skill: "reading", answered: 0, wrong: 0, rate_per_100: null },
  ],
  by_cause: [{ cause: "SPELLING", count: 12, share: 0.4 }],
  other_count: 3,
  by_question_type: [
    { question_type: "form_completion", answered: 40, wrong: 8, rate_per_100: 20.0 },
  ],
  timeline: [{ date: "2026-12-14", answered: 20, wrong: 4 }],
};

export type LearningCall =
  | "listErrorPatterns"
  | "getErrorPattern"
  | "setErrorPatternStatus"
  | "updateError"
  | "getErrorStats"
  | "getListeningLevel"
  | "placeListeningLevel"
  | "getListeningSuggested";

function reply(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
      ...headers,
    },
  });
}

function problem(
  status: number,
  code: string,
  errors?: { field: string; code: string }[],
): Response {
  return reply(status, problemBody({ status, code, ...(errors === undefined ? {} : { errors }) }));
}

export interface FakeSuggestion {
  suggestion: SuggestionBody["suggestion"];
  ask_blank_reason: boolean;
  excluded: SuggestionBody["excluded"];
}

/** What the learning routes of the fake server hold and what they were sent. */
export class FakeLearning {
  queue: FakeQueue = { limit: 5, queue: [], remaining: 0 };
  prompts = new Map<string, FakeDiagnosisPrompt>();
  transcript: FakeTranscript | null = null;
  /** The status and code every call to a section transcript answers, when set. */
  transcriptFailure: { status: number; code: string } | null = null;
  suggest: (facts: Record<string, unknown>) => FakeSuggestion = () => ({
    suggestion: { cause: "NOT_HEARD", confidence: "medium", why: "REPLAYED_STILL_WRONG" },
    ask_blank_reason: false,
    excluded: null,
  });
  /** Level the next `saveDictation` answers. */
  dictationAnswer: Schemas["DictationSaved"] = { next_level: "words", change: "keep" };
  patterns: FakePattern[] = [];
  readonly errorsOf = new Map<string, FakeError[]>();
  stats: FakeStats = EXAMPLE_STATS;
  /** Transcripts and refusals by section id; they win over `transcript`. */
  readonly transcripts = new Map<string, FakeTranscript>();
  readonly transcriptFailures = new Map<string, { status: number; code: string }>();
  level: Schemas["ListeningLevel"] = {
    level: 1,
    open_part: 1,
    reason: "DEFAULT_LEVEL",
    placed_at: null,
  };
  readonly placements: Record<string, unknown>[] = [];
  /** The answers of the next calls; the last one repeats. */
  suggestedAnswers: Schemas["ListeningSuggested"][] = [{ level: 1, items: [], composing: false }];
  /** Outcomes the next calls answer instead of the normal one, per call. */
  readonly failures = new Map<LearningCall, { status: number; code: string }[]>();
  readonly patternQueries: string[] = [];
  readonly statsQueries: string[] = [];
  readonly statusCalls: { id: string; body: Record<string, unknown> }[] = [];
  readonly errorUpdates: { id: string; body: Record<string, unknown> }[] = [];
  readonly savedDiagnoses: { questionId: string; body: Record<string, unknown> }[] = [];
  readonly suggestions: { questionId: string; body: Record<string, unknown> }[] = [];
  readonly dictations: Record<string, unknown>[] = [];
  readonly activity: Record<string, unknown>[] = [];
  private readonly diagnosisByOp = new Map<string, Schemas["Diagnosis"]>();
  private readonly dictationByOp = new Set<string>();

  fail(call: LearningCall, ...outcomes: { status: number; code: string }[]): void {
    this.failures.set(call, [...(this.failures.get(call) ?? []), ...outcomes]);
  }

  private failed(call: LearningCall): Response | null {
    const next = this.failures.get(call)?.shift();
    return next === undefined ? null : problem(next.status, next.code);
  }

  private errorBook(method: string, url: URL, input: Record<string, unknown>): Response | null {
    if (method === "GET" && url.pathname === "/api/v1/error-patterns") {
      this.patternQueries.push(url.search);
      const failure = this.failed("listErrorPatterns");
      if (failure !== null) {
        return failure;
      }
      const tab = url.searchParams.get("tab") ?? "to_fix";
      const skill = url.searchParams.get("skill");
      const limit = Number(url.searchParams.get("limit") ?? (tab === "to_fix" ? 3 : 20));
      const start = Number(url.searchParams.get("cursor") ?? 0);
      const all = this.patterns
        .filter((item) => (tab === "fixed" ? item.status === "fixed" : item.status !== "fixed"))
        .filter((item) => skill === null || item.skill === skill);
      const items = all.slice(start, start + limit);
      const more = tab !== "to_fix" && start + items.length < all.length;
      return reply(200, {
        items,
        next_cursor: more ? String(start + items.length) : null,
        has_more: more,
      });
    }
    const one = /^\/api\/v1\/error-patterns\/([^/]+)(\/status)?$/.exec(url.pathname);
    if (one !== null) {
      const pattern = this.patterns.find((item) => item.id === one[1]);
      if (method === "GET") {
        const failure = this.failed("getErrorPattern");
        if (failure !== null) {
          return failure;
        }
        if (pattern === undefined) {
          return problem(404, "NOT_FOUND");
        }
        const limit = Number(url.searchParams.get("limit") ?? 20);
        const start = Number(url.searchParams.get("cursor") ?? 0);
        const all = this.errorsOf.get(pattern.id) ?? [];
        const items = all.slice(start, start + limit);
        const more = start + items.length < all.length;
        return reply(200, {
          pattern,
          items,
          next_cursor: more ? String(start + items.length) : null,
          has_more: more,
        });
      }
      if (method === "POST" && one[2] !== undefined) {
        this.statusCalls.push({ id: one[1] ?? "", body: input });
        const failure = this.failed("setErrorPatternStatus");
        if (failure !== null) {
          return failure;
        }
        if (pattern === undefined) {
          return problem(404, "NOT_FOUND");
        }
        const wantsFixed = input["status"] === "fixed";
        if (wantsFixed === (pattern.status === "fixed")) {
          return problem(409, "INVALID_STATUS_CHANGE");
        }
        pattern.status = wantsFixed ? "fixed" : "fixing";
        pattern.suggest_fixed = false;
        return reply(200, pattern);
      }
    }
    const error = /^\/api\/v1\/errors\/([^/]+)$/.exec(url.pathname);
    if (method === "PATCH" && error !== null) {
      this.errorUpdates.push({ id: error[1] ?? "", body: input });
      const failure = this.failed("updateError");
      if (failure !== null) {
        return failure;
      }
      const row = [...this.errorsOf.values()].flat().find((item) => item.id === error[1]);
      if (row === undefined) {
        return problem(404, "NOT_FOUND");
      }
      const cause = input["cause"];
      if (typeof cause !== "string" || !/^[A-Z][A-Z0-9_]*$/.test(cause) || cause === "INVALID") {
        return problem(422, "VALIDATION_FAILED", [{ field: "cause", code: "INVALID_CAUSE" }]);
      }
      row.cause = cause;
      row.cause_by = "user";
      return reply(200, row);
    }
    if (method === "GET" && url.pathname === "/api/v1/errors/stats") {
      this.statsQueries.push(url.search);
      const failure = this.failed("getErrorStats");
      if (failure !== null) {
        return failure;
      }
      return reply(200, {
        ...this.stats,
        range: url.searchParams.get("range") ?? this.stats.range,
        mode: url.searchParams.get("mode") ?? this.stats.mode,
      });
    }
    return null;
  }

  private listening(method: string, url: URL, input: Record<string, unknown>): Response | null {
    if (method === "GET" && url.pathname === "/api/v1/listening/level") {
      return this.failed("getListeningLevel") ?? reply(200, this.level);
    }
    if (method === "POST" && url.pathname === "/api/v1/listening/placement") {
      this.placements.push(input);
      const failure = this.failed("placeListeningLevel");
      if (failure !== null) {
        return failure;
      }
      const answers = (input["answers"] ?? []) as { step: number; result: string }[];
      const firstNo = answers.findIndex((answer) => answer.result !== "yes");
      this.level = {
        level: input["skip"] === true ? 1 : 1 + (firstNo < 0 ? answers.length : firstNo),
        open_part: 1,
        reason: input["skip"] === true ? "SKIPPED" : "PLACED",
        placed_at: "2026-12-14T09:30:00Z",
      };
      return reply(200, this.level);
    }
    if (method === "GET" && url.pathname === "/api/v1/listening/suggested") {
      const failure = this.failed("getListeningSuggested");
      if (failure !== null) {
        return failure;
      }
      const next =
        this.suggestedAnswers.length > 1 ? this.suggestedAnswers.shift() : this.suggestedAnswers[0];
      return reply(200, next);
    }
    return null;
  }

  seedQueue(items: Schemas["DiagnosisQueueItem"][], remaining = 0): void {
    this.queue = { limit: 5, queue: items, remaining };
  }

  handle(method: string, url: URL, body: unknown): Response | null {
    const input = (body ?? {}) as Record<string, unknown>;
    const own = this.listening(method, url, input);
    if (own !== null) {
      return own;
    }
    const book = this.errorBook(method, url, input);
    if (book !== null) {
      return book;
    }
    if (method === "POST" && url.pathname === "/api/v1/listening/dictations") {
      this.dictations.push(input);
      const op = String(input["op_id"]);
      if (!this.dictationByOp.has(op)) {
        this.dictationByOp.add(op);
      }
      return reply(200, this.dictationAnswer);
    }
    if (method === "POST" && url.pathname === "/api/v1/activity") {
      this.activity.push(input);
      const items = (input["items"] ?? []) as { op_id: string }[];
      return reply(200, { applied: items.map((item) => item.op_id), duplicates: [], rejected: [] });
    }
    const transcript = /^\/api\/v1\/listening\/sections\/([^/]+)\/transcript$/.exec(url.pathname);
    if (method === "GET" && transcript !== null) {
      const refused = this.transcriptFailures.get(transcript[1] ?? "") ?? this.transcriptFailure;
      if (refused !== null) {
        return problem(refused.status, refused.code);
      }
      const own = this.transcripts.get(transcript[1] ?? "");
      if (own !== undefined) {
        return reply(200, own, { "Cache-Control": "private, no-store" });
      }
      if (this.transcript === null || this.transcript.section_id !== transcript[1]) {
        return problem(404, "NOT_FOUND");
      }
      return reply(200, this.transcript, { "Cache-Control": "private, no-store" });
    }
    const queue = /^\/api\/v1\/attempts\/([^/]+)\/diagnoses$/.exec(url.pathname);
    if (method === "GET" && queue !== null) {
      return reply(200, this.queue);
    }
    const one = /^\/api\/v1\/attempts\/([^/]+)\/diagnoses\/([^/]+)(\/suggestion)?$/.exec(
      url.pathname,
    );
    if (one === null) {
      return null;
    }
    const questionId = one[2] ?? "";
    const prompt = this.prompts.get(questionId);
    if (prompt === undefined) {
      return problem(404, "NOT_FOUND");
    }
    if (method === "GET") {
      return reply(200, prompt);
    }
    if (one[3] !== undefined) {
      this.suggestions.push({ questionId, body: input });
      return reply(200, this.suggest(input));
    }
    const op = String(input["op_id"]);
    const stored = this.diagnosisByOp.get(op);
    if (stored !== undefined) {
      return reply(200, stored, { "Idempotent-Replayed": "true" });
    }
    this.savedDiagnoses.push({ questionId, body: input });
    const saved = {
      ...input,
      id: `${ID}6b7a9c0d9${String(this.savedDiagnoses.length).padStart(3, "0")}`,
      attempt_id: one[1] ?? "",
      question_ids: [questionId, ...prompt.pair_question_ids],
      system_cause: "NOT_HEARD",
      created_at: "2026-12-15T09:30:00Z",
    } as unknown as Schemas["Diagnosis"];
    this.diagnosisByOp.set(op, saved);
    for (const item of this.queue.queue) {
      if (item.question_id === questionId) {
        item.state = "done";
      }
    }
    return reply(201, saved);
  }
}
