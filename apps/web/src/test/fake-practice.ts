import type { PracticeComponents } from "@learn-ielts/api";

import { problemBody } from "./fake-content";

type Schemas = PracticeComponents["schemas"];
type AttemptState = Schemas["AttemptState"];
type ResponseOp = Schemas["ResponseOp"];
type ResponseValue = Schemas["ResponseValue"];
type CurrentResponse = Schemas["CurrentResponse"];
type RejectedOp = Schemas["RejectedOp"];

export interface FakeSegment {
  kind: "audio" | "silence";
  source_start_ms: number;
  source_end_ms: number;
  play_start_ms: number;
  duration_ms: number;
}

export interface FakeAudioPart {
  part: number;
  media_id: string;
  duration_ms: number;
  sha256: string;
  segments?: FakeSegment[];
}

export interface FakeQuestion {
  id: string;
  number: number;
  part: number;
  question_type: string;
  prompt: string;
  word_limit?: { words: number; numbers: number };
  options?: { letter: string; text: string }[];
  question_group?: number;
}

export type FakeGroup = NonNullable<Schemas["AttemptContent"]["question_groups"]>[number];

export interface AttemptRecord {
  id: string;
  owner: string;
  state: AttemptState;
  previous: AttemptState;
  token: string;
  device: string;
  remainingMs: number | undefined;
  /** Page time at which `remainingMs` was set; it counts down while listening or reviewing. */
  remainingAt: number;
  audioPosMs: number | undefined;
  questions: FakeQuestion[];
  groups: FakeGroup[] | undefined;
  flags: string[];
  interruptions: { count: number; total_ms: number };
  interruptLimit: number | undefined;
  audio: FakeAudioPart[];
  reviewMs: number;
  responses: Map<string, { value: ResponseValue; seq: number; op_id: string }>;
  seenOps: Map<string, ResponseOp>;
  /** Every operation the server ever saw, in arrival order, counting repeats of one `op_id` once. */
  stored: ResponseOp[];
  aside: ResponseOp[];
  events: { seq: number; type: string }[];
  heartbeats: { audio_pos_ms: number | undefined }[];
  leaves: number;
  claims: number;
  version: number;
  annotations: Schemas["Annotations"];
  /** Every list a `PUT annotations` stored, in order. */
  annotationPuts: { version: number; items: Schemas["Annotation"][] }[];
  /** The next `PUT annotations` answers 412 once for each entry. */
  annotationOutdated: number;
  /** What `submit` stored: the real reason and the answers it carried. */
  submitted: { reason: "user" | "timeout"; finalOps: ResponseOp[] } | null;
  /** Reshapes the result `GET result` returns. */
  shapeResult: (base: Schemas["AttemptResult"]) => Schemas["AttemptResult"];
  /** The next `GET result` answers 503 with `Retry-After: 1` this many times. */
  resultUnavailable: number;
  /** Set for a practice attempt. */
  practice: {
    reveal: Schemas["RevealPolicy"];
    timerMs: number | undefined;
    revealed: Schemas["RevealedQuestion"][];
    selection?: number[] | undefined;
  } | null;
  /** Every body `POST reveal` received, in order. */
  revealCalls: unknown[];
}

export interface SeedOptions {
  id?: string;
  owner: string;
  state?: AttemptState;
  questions?: FakeQuestion[];
  groups?: FakeGroup[];
  interruptLimit?: number;
  audio?: FakeAudioPart[];
  remainingMs?: number;
  audioPosMs?: number;
  reviewMs?: number;
  token?: string;
  practice?: { reveal?: Schemas["RevealPolicy"]; timerMs?: number; selection?: number[] };
  revealed?: Schemas["RevealedQuestion"][];
}

const ID_BASE = "0192f9a0-7c3e-7b52-9a10-3d5e8f1a";
export const ATTEMPT_ID = `${ID_BASE}2b01`;
export const questionId = (n: number) =>
  `0192f9a0-7c3e-7b52-9a10-3d5e8f2b${String(n).padStart(4, "0")}`;
export const mediaId = (part: number) => `0192f9a0-7c3e-7b52-9a10-3d5e8f3c000${String(part)}`;

/** Forty questions, ten per Part, all fill-in; the prompt of each carries one blank. */
export function fillQuestions(count = 40): FakeQuestion[] {
  return Array.from({ length: count }, (_, index) => {
    const number = index + 1;
    return {
      id: questionId(number),
      number,
      part: Math.floor(index / 10) + 1,
      question_type: number % 2 === 0 ? "note_completion" : "form_completion",
      prompt: `Item ${String(number)} is ______ today`,
      word_limit: { words: 2, numbers: 1 },
    };
  });
}

const LETTERS = ["A", "B", "C", "D", "E"];
export const choiceOptions = (count: number): { letter: string; text: string }[] =>
  LETTERS.slice(0, count).map((letter) => ({ letter, text: `Choice ${letter}` }));

/**
 * A Listening test with one question of each kind: fill-in (1 to 3), one choice (4), choose two
 * (5 and 6), matching (7 to 9) and a map (10). Questions 11 to 40 are fill-in.
 */
export function mixedTest(): { questions: FakeQuestion[]; groups: FakeGroup[] } {
  const base = fillQuestions();
  const make = (
    number: number,
    type: string,
    group: number,
    extra: Partial<FakeQuestion> = {},
  ): FakeQuestion => ({
    id: questionId(number),
    number,
    part: 1,
    question_type: type,
    prompt: `Prompt ${String(number)}`,
    question_group: group,
    ...extra,
  });
  const questions: FakeQuestion[] = [
    ...base.slice(0, 3).map((q) => ({ ...q, question_group: 1 })),
    make(4, "multiple_choice", 2, { options: choiceOptions(3) }),
    make(5, "multiple_choice_many", 3, { options: choiceOptions(5) }),
    make(6, "multiple_choice_many", 3, { options: choiceOptions(5) }),
    make(7, "matching", 4),
    make(8, "matching", 4),
    make(9, "matching", 4),
    make(10, "map_labelling", 5),
    ...base.slice(10),
  ];
  const groups: FakeGroup[] = [
    {
      position: 1,
      part: 1,
      type: "form_completion",
      first_question: 1,
      last_question: 3,
      instruction: "Complete the form.",
    },
    {
      position: 2,
      part: 1,
      type: "multiple_choice",
      first_question: 4,
      last_question: 4,
      instruction: "Choose the correct letter.",
    },
    {
      position: 3,
      part: 1,
      type: "multiple_choice_many",
      first_question: 5,
      last_question: 6,
      instruction: "Choose TWO letters.",
    },
    {
      position: 4,
      part: 1,
      type: "matching",
      first_question: 7,
      last_question: 9,
      instruction: "Match each item with a letter.",
      shared_text: "Shared list text",
      options: choiceOptions(5),
    },
    {
      position: 5,
      part: 1,
      type: "map_labelling",
      first_question: 10,
      last_question: 10,
      instruction: "Label the map.",
      options: choiceOptions(4),
    },
  ];
  return { questions, groups };
}

export const PART_MS = 60_000;

export function audioParts(parts = 4): FakeAudioPart[] {
  return Array.from({ length: parts }, (_, index) => ({
    part: index + 1,
    media_id: mediaId(index + 1),
    duration_ms: PART_MS,
    sha256: "",
  }));
}

const ALLOWED_AFTER: Record<string, { from: AttemptState[]; to: AttemptState | null }> = {
  sound_check_passed: { from: ["sound_check"], to: null },
  audio_ready: { from: ["sound_check"], to: null },
  exam_started: { from: ["sound_check"], to: "listening" },
  audio_ended: { from: ["listening"], to: "review_2min" },
  tab_hidden: { from: ["sound_check", "listening", "review_2min", "interrupted"], to: null },
  tab_visible: { from: ["sound_check", "listening", "review_2min", "interrupted"], to: null },
};

function remainingField(ms: number | undefined): { remaining_ms?: number } {
  return ms === undefined ? {} : { remaining_ms: ms };
}

function json(status: number, body: unknown): Response {
  if (status === 204 || body === null) {
    return new Response(null, { status });
  }
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
    },
  });
}

function problem(status: number, code: string, extra?: Record<string, unknown>): Response {
  return json(status, problemBody({ status, code, ...(extra === undefined ? {} : { extra }) }));
}

/** An in-memory practice service that follows the contract text. */
export class FakePractice {
  readonly attempts = new Map<string, AttemptRecord>();
  readonly media = new Map<string, Uint8Array>();
  serverNow: () => number = () => Date.now();
  private tokenCounter = 0;
  private attemptCounter = 0;
  /** Sections the server refuses to start: the codes it answers with. */
  readonly refused = new Map<string, string[]>();
  /** Every body `POST /attempts` received, in order. */
  readonly createBodies: unknown[] = [];

  seed(options: SeedOptions): AttemptRecord {
    const questions = options.questions ?? fillQuestions();
    const record: AttemptRecord = {
      id: options.id ?? ATTEMPT_ID,
      owner: options.owner,
      state: options.state ?? "sound_check",
      previous: "listening",
      token: options.token ?? this.newToken(),
      device: "Chrome",
      remainingMs: options.remainingMs,
      remainingAt: performance.now(),
      audioPosMs: options.audioPosMs,
      questions,
      groups: options.groups,
      flags: [],
      interruptions: { count: 0, total_ms: 0 },
      interruptLimit: options.interruptLimit,
      audio: options.audio ?? audioParts(),
      reviewMs: options.reviewMs ?? 120_000,
      responses: new Map(),
      seenOps: new Map(),
      stored: [],
      aside: [],
      events: [],
      heartbeats: [],
      leaves: 0,
      claims: 0,
      version: 0,
      annotations: { items: [], version: 0 },
      annotationPuts: [],
      annotationOutdated: 0,
      submitted: null,
      shapeResult: (base) => base,
      resultUnavailable: 0,
      practice:
        options.practice === undefined
          ? null
          : {
              reveal: options.practice.reveal ?? "after_group",
              timerMs: options.practice.timerMs,
              revealed: options.revealed ?? [],
              selection: options.practice.selection,
            },
      revealCalls: [],
    };
    this.attempts.set(record.id, record);
    return record;
  }

  attempt(id = ATTEMPT_ID): AttemptRecord {
    const found = this.attempts.get(id);
    if (found === undefined) {
      throw new Error(`No attempt ${id} in the fake server`);
    }
    return found;
  }

  /** Another device or tab presses Continue here. */
  claimElsewhere(id = ATTEMPT_ID): string {
    const record = this.attempt(id);
    record.token = this.newToken();
    record.device = "Firefox";
    return record.token;
  }

  /** The server sets a new figure for the time left. */
  setRemaining(ms: number | undefined, id = ATTEMPT_ID): void {
    const record = this.attempt(id);
    record.remainingMs = ms;
    record.remainingAt = performance.now();
  }

  private remaining(record: AttemptRecord): number | undefined {
    if (record.remainingMs === undefined) {
      return undefined;
    }
    const ticking =
      record.state === "listening" ||
      record.state === "review_2min" ||
      record.state === "practicing";
    return ticking
      ? Math.max(Math.round(record.remainingMs - (performance.now() - record.remainingAt)), 0)
      : record.remainingMs;
  }

  setState(state: AttemptState, id = ATTEMPT_ID): void {
    const record = this.attempt(id);
    if (this.remaining(record) !== undefined) {
      this.setRemaining(this.remaining(record), id);
    }
    if (state === "interrupted" && record.state !== "interrupted") {
      record.previous = record.state;
    }
    record.state = state;
  }

  /** Another device saved a value. */
  serverSet(questionId: string, value: ResponseValue, seq: number, id = ATTEMPT_ID): void {
    const record = this.attempt(id);
    record.responses.set(questionId, { value, seq, op_id: `server-${String(seq)}` });
    record.version = Math.max(record.version, seq);
  }

  valueOf(questionId: string, id = ATTEMPT_ID): ResponseValue | undefined {
    return this.attempt(id).responses.get(questionId)?.value;
  }

  private newToken(): string {
    this.tokenCounter += 1;
    return `lease-token-${String(this.tokenCounter)}`;
  }

  private status(record: AttemptRecord): Schemas["AttemptStatus"] {
    return {
      id: record.id,
      version_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
      state: record.state,
      mode: record.practice === null ? "exam" : "practice",
      server_time: new Date(this.serverNow()).toISOString(),
      ...remainingField(this.remaining(record)),
      ...(record.practice === null ? {} : { practice: this.practiceInfo(record) }),
      ...(record.audioPosMs === undefined ? {} : { audio_pos_ms: record.audioPosMs }),
      lease: {
        device_name: record.device,
        claimed_at: "2026-11-27T09:00:00Z",
        last_seen_at: "2026-11-27T09:05:00Z",
        possibly_gone: false,
      },
      interruptions: record.interruptions,
      flags: record.flags as Schemas["AttemptStatus"]["flags"],
    };
  }

  private practiceInfo(record: AttemptRecord): Schemas["PracticeInfo"] {
    const practice = record.practice;
    return {
      reveal: practice?.reveal ?? "after_group",
      ...(practice?.timerMs === undefined ? {} : { timer_ms: practice.timerMs }),
      revealed: practice?.revealed ?? [],
      ...(practice?.selection === undefined
        ? {}
        : { selection: { type: "question_groups", positions: practice.selection } }),
    };
  }

  /** The rule the fake server grades by: odd numbers are right when something was answered. */
  private reveal(
    record: AttemptRecord,
    input: Record<string, unknown>,
  ): Schemas["RevealedQuestion"][] {
    const scope = (input["scope"] ?? {}) as { type?: string; number?: number; position?: number };
    const chosen = record.questions.filter((q) => {
      if (scope.type === "question") {
        return q.number === scope.number;
      }
      if (scope.type === "group") {
        const group = record.groups?.find((g) => g.position === scope.position);
        return (
          group !== undefined && q.number >= group.first_question && q.number <= group.last_question
        );
      }
      return true;
    });
    const out: Schemas["RevealedQuestion"][] = [];
    for (const q of chosen) {
      const value = record.responses.get(q.id)?.value ?? null;
      const answered = value !== null && value.length > 0;
      const item: Schemas["RevealedQuestion"] = answered
        ? { question_id: q.id, number: q.number, answered, correct: q.number % 2 === 1 }
        : { question_id: q.id, number: q.number, answered };
      out.push(item);
      if (answered && !(record.practice?.revealed ?? []).some((r) => r.question_id === q.id)) {
        record.practice?.revealed.push(item);
      }
    }
    return out;
  }

  private current(record: AttemptRecord): CurrentResponse[] {
    return [...record.responses.entries()].map(([question_id, v]) => ({
      question_id,
      value: v.value,
      seq: v.seq,
    }));
  }

  private closed(record: AttemptRecord): boolean {
    return record.state === "submitted" || record.state === "graded" || record.state === "expired";
  }

  private apply(
    record: AttemptRecord,
    ops: readonly ResponseOp[],
  ): { applied: string[]; rejected: RejectedOp[] } {
    const applied: string[] = [];
    const rejected: RejectedOp[] = [];
    const known = new Set(record.questions.map((q) => q.id));
    for (const op of ops) {
      if (record.seenOps.has(op.op_id)) {
        applied.push(op.op_id);
        continue;
      }
      if (!known.has(op.question_id)) {
        rejected.push({ op_id: op.op_id, reason: "UNKNOWN_QUESTION" });
        continue;
      }
      const type = record.questions.find((q) => q.id === op.question_id)?.question_type;
      const validValue =
        op.value === null ||
        typeof op.value === "string" ||
        (type === "multiple_choice_many" &&
          Array.isArray(op.value) &&
          op.value.length <= 10 &&
          op.value.every((item) => typeof item === "string" && item.length <= 100));
      if (!validValue || (typeof op.value === "string" && op.value.length > 200)) {
        rejected.push({ op_id: op.op_id, reason: "INVALID_VALUE" });
        continue;
      }
      if (Date.parse(op.client_ts) > this.serverNow() + 5000) {
        rejected.push({ op_id: op.op_id, reason: "FUTURE_TIMESTAMP" });
        continue;
      }
      const have = record.responses.get(op.question_id);
      if (record.practice?.revealed.some((r) => r.question_id === op.question_id) === true) {
        rejected.push({
          op_id: op.op_id,
          reason: "REVEALED",
          ...(have === undefined
            ? {}
            : { current: { question_id: op.question_id, value: have.value, seq: have.seq } }),
        });
        continue;
      }
      if (have !== undefined && have.seq > op.seq) {
        rejected.push({
          op_id: op.op_id,
          reason: "STALE",
          current: { question_id: op.question_id, value: have.value, seq: have.seq },
        });
        continue;
      }
      if (have !== undefined && have.seq === op.seq && have.op_id !== op.op_id) {
        rejected.push({
          op_id: op.op_id,
          reason: "SEQ_CONFLICT",
          current: { question_id: op.question_id, value: have.value, seq: have.seq },
        });
        continue;
      }
      record.responses.set(op.question_id, { value: op.value, seq: op.seq, op_id: op.op_id });
      record.seenOps.set(op.op_id, op);
      record.stored.push(op);
      record.version = Math.max(record.version, op.seq);
      applied.push(op.op_id);
    }
    return { applied, rejected };
  }

  /** `null` means the path is not one of the practice calls. */
  handle(method: string, url: URL, body: unknown, userId: string): Response | null {
    if (method === "POST" && url.pathname === "/api/v1/media/links") {
      return this.mediaLinks(body);
    }
    if (method === "POST" && url.pathname === "/api/v1/sync/attempts") {
      return this.sync(body, userId);
    }
    if (method === "POST" && url.pathname === "/api/v1/attempts") {
      return this.create(body, userId);
    }
    const match = /^\/api\/v1\/attempts\/([^/]+)(?:\/([a-z]+))?$/.exec(url.pathname);
    if (match === null) {
      return null;
    }
    const record = this.attempts.get(match[1] ?? "");
    if (record === undefined || record.owner !== userId) {
      return problem(404, "NOT_FOUND");
    }
    const action = match[2] ?? "";
    const input = (body ?? {}) as Record<string, unknown>;
    const holds = input["lease_token"] === record.token;
    const lost = () => problem(409, "ATTEMPT_LEASE_LOST");
    switch (`${method} ${action}`) {
      case "GET ":
        return json(200, this.status(record));
      case "GET content":
        return json(200, this.content(record));
      case "POST claim":
        record.token = this.newToken();
        record.device = typeof input["device_name"] === "string" ? input["device_name"] : "Chrome";
        record.claims += 1;
        return json(200, {
          lease_token: record.token,
          state: record.state,
          server_time: new Date(this.serverNow()).toISOString(),
          ...remainingField(this.remaining(record)),
          version: record.version,
          responses: this.current(record),
          annotations: record.annotations,
          ...(record.practice === null ? {} : { practice: this.practiceInfo(record) }),
        });
      case "PATCH responses": {
        if (!holds) {
          return lost();
        }
        const ops = (input["ops"] ?? []) as ResponseOp[];
        if (this.closed(record)) {
          record.aside.push(...ops);
          return problem(409, "ALREADY_SUBMITTED");
        }
        const outcome = this.apply(record, ops);
        return json(200, { ...outcome, version: record.version });
      }
      case "POST events": {
        if (!holds) {
          return lost();
        }
        return this.event(record, input);
      }
      case "POST heartbeat": {
        if (!holds) {
          return lost();
        }
        if (this.closed(record)) {
          return problem(409, "ALREADY_SUBMITTED");
        }
        const pos = input["audio_pos_ms"];
        record.heartbeats.push({ audio_pos_ms: typeof pos === "number" ? pos : undefined });
        if (typeof pos === "number") {
          record.audioPosMs = pos;
        }
        return json(200, {
          state: record.state,
          server_time: new Date(this.serverNow()).toISOString(),
          ...remainingField(this.remaining(record)),
          flags: record.flags,
          interruptions: record.interruptions,
        });
      }
      case "POST leave":
        if (!holds) {
          return lost();
        }
        record.leaves += 1;
        return json(204, null);
      case "GET annotations":
        return json(200, record.annotations);
      case "PUT annotations": {
        if (!holds) {
          return lost();
        }
        if (this.closed(record)) {
          return problem(409, "ALREADY_SUBMITTED");
        }
        if (record.annotationOutdated > 0) {
          record.annotationOutdated -= 1;
          record.annotations = { ...record.annotations, version: record.annotations.version + 1 };
          return problem(412, "ANNOTATIONS_OUTDATED");
        }
        const items = input["items"];
        if (typeof input["version"] !== "number" || !this.validAnnotations(record, items)) {
          return problem(422, "VALIDATION_FAILED");
        }
        if (input["version"] < record.annotations.version) {
          return problem(412, "ANNOTATIONS_OUTDATED");
        }
        record.annotationPuts.push({ version: input["version"], items });
        record.annotations = { items, version: record.annotations.version + 1 };
        return json(200, record.annotations);
      }
      case "POST submit":
        if (!holds) {
          return lost();
        }
        return this.submit(record, input);
      case "POST reveal": {
        if (!holds) {
          return lost();
        }
        record.revealCalls.push(body);
        if (record.practice === null) {
          return problem(403, "NOT_IN_EXAM");
        }
        if (this.closed(record)) {
          return problem(409, "ALREADY_SUBMITTED");
        }
        return json(200, { revealed: this.reveal(record, input) });
      }
      case "GET result":
        return this.result(record);
      default:
        return problem(404, "NOT_FOUND");
    }
  }

  private create(body: unknown, userId: string): Response {
    const input = (body ?? {}) as {
      mode?: unknown;
      target?: { id?: unknown; positions?: number[] };
      options?: { device_name?: unknown; timer_ms?: number; reveal?: Schemas["RevealPolicy"] };
    };
    this.createBodies.push(body);
    const practice = input.mode === "practice";
    const section = input.target?.id;
    if (typeof section !== "string" || typeof input.options?.device_name !== "string") {
      return problem(422, "VALIDATION_FAILED");
    }
    const active = [...this.attempts.values()].find(
      (item) => item.owner === userId && !this.closed(item) && item.practice === null,
    );
    if (active !== undefined && !practice) {
      return problem(409, "ACTIVE_ATTEMPT_EXISTS", { attempt_id: active.id });
    }
    const codes = this.refused.get(section);
    if (codes !== undefined) {
      return json(
        422,
        problemBody({
          status: 422,
          code: "EXAM_NOT_ALLOWED",
          errors: codes.map((code) => ({ field: "target.id", code })),
        }),
      );
    }
    this.attemptCounter += 1;
    const record = this.seed({
      id: `0192f9a0-7c3e-7b52-9a10-3d5e8f6a${String(this.attemptCounter).padStart(4, "0")}`,
      owner: userId,
      state: practice ? "practicing" : "sound_check",
      ...(practice
        ? {
            practice: {
              reveal: input.options.reveal ?? "after_group",
              ...(input.target?.positions === undefined
                ? {}
                : { selection: input.target.positions }),
              ...(input.options.timer_ms === undefined ? {} : { timerMs: input.options.timer_ms }),
            },
            ...(input.options.timer_ms === undefined
              ? {}
              : { remainingMs: input.options.timer_ms }),
          }
        : {}),
      audio: [1, 2, 3, 4].map((part) => ({
        part,
        media_id: mediaId(part),
        duration_ms: PART_MS,
        sha256: "",
      })),
    });
    record.device = input.options.device_name;
    return json(201, {
      ...this.status(record),
      lease_token: record.token,
      audio: record.audio,
      rules: this.content(record).rules,
    });
  }

  private submit(record: AttemptRecord, input: Record<string, unknown>): Response {
    const reason = input["reason"] === "timeout" ? "timeout" : "user";
    const finalOps = (input["final_ops"] ?? []) as ResponseOp[];
    if (finalOps.length > 100) {
      return problem(422, "VALIDATION_FAILED");
    }
    if (record.state === "expired" && reason === "user") {
      return problem(409, "SECTION_LOCKED");
    }
    if (this.closed(record)) {
      return json(200, this.submitBody(record));
    }
    if (record.state === "created" || record.state === "sound_check") {
      return problem(409, "INVALID_TRANSITION");
    }
    const left = this.remaining(record);
    const believed = reason === "timeout" && (left === undefined || left <= 3000);
    this.apply(record, finalOps);
    record.submitted = { reason: believed ? "timeout" : "user", finalOps };
    record.state = "graded";
    return json(200, this.submitBody(record));
  }

  private submitBody(record: AttemptRecord): Schemas["SubmitResult"] {
    return {
      attempt_id: record.id,
      state: record.state,
      submitted_at: new Date(this.serverNow()).toISOString(),
      reason: record.submitted?.reason ?? "timeout",
    };
  }

  private result(record: AttemptRecord): Response {
    if (!this.closed(record)) {
      return problem(409, "NOT_SUBMITTED");
    }
    if (record.resultUnavailable > 0) {
      record.resultUnavailable -= 1;
      return new Response(JSON.stringify(problemBody({ status: 503, code: "UNAVAILABLE" })), {
        status: 503,
        headers: { "Content-Type": "application/problem+json", "Retry-After": "1" },
      });
    }
    return json(200, record.shapeResult(this.resultBody(record)));
  }

  /** Half the answers right; every other wrong row has evidence, some with times. */
  private resultBody(record: AttemptRecord): Schemas["AttemptResult"] {
    const questions: Schemas["ResultQuestion"][] = record.questions.map((q, index) => {
      const given = record.responses.get(q.id)?.value ?? null;
      const correct = q.number % 2 === 1;
      return {
        question_id: q.id,
        number: q.number,
        part: Math.min(Math.max(q.part, 1), 4),
        given,
        correct,
        accepted: [`answer ${String(q.number)}`],
        ...(correct ? {} : { reason: given === null ? ("EMPTY" as const) : ("WRONG" as const) }),
        ...(index % 3 === 0
          ? {
              evidence: {
                text: `Evidence for ${String(q.number)}`,
                ...(index % 2 === 0 ? { start_ms: 65_000, end_ms: 71_500 } : {}),
              },
            }
          : {}),
      };
    });
    return {
      attempt_id: record.id,
      state: record.state,
      raw: questions.filter((q) => q.correct).length,
      max: questions.length,
      band: 5,
      band_table_version: 1,
      band_estimate: true,
      flags: [],
      grade_version: 1,
      questions,
    };
  }

  /** The server's rules for a list of annotations. */
  private validAnnotations(
    record: AttemptRecord,
    items: unknown,
  ): items is Schemas["Annotation"][] {
    if (!Array.isArray(items) || items.length > 500) {
      return false;
    }
    const allowed = new Set(["id", "kind", "question_id", "start", "end", "text"]);
    const ids = new Set(record.questions.map((q) => q.id));
    const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
    return (items as Record<string, unknown>[]).every((item) => {
      if (Object.keys(item).some((key) => !allowed.has(key))) {
        return false;
      }
      const { id, kind, question_id: question, start, end, text } = item;
      if (typeof id !== "string" || !uuid.test(id)) {
        return false;
      }
      if (typeof question !== "string" || !ids.has(question)) {
        return false;
      }
      if (typeof text === "string" && text.length > 2000) {
        return false;
      }
      if (kind === "highlight") {
        return typeof start === "number" && typeof end === "number" && start <= end;
      }
      return kind === "note" || kind === "mark";
    });
  }

  /** The next `PUT annotations` is refused with 412 once; the list is read again afterwards. */
  outdateAnnotationsOnce(id = ATTEMPT_ID): void {
    this.attempt(id).annotationOutdated += 1;
  }

  /** Another device saved annotations. */
  serverAnnotations(items: Schemas["Annotation"][], id = ATTEMPT_ID): void {
    const record = this.attempt(id);
    record.annotations = { items, version: record.annotations.version + 1 };
  }

  private content(record: AttemptRecord): Schemas["AttemptContent"] {
    const parts = [...new Set(record.questions.map((q) => q.part))];
    return {
      attempt_id: record.id,
      version_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
      section_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e03",
      skill: "listening",
      parts: parts.map((part) => ({ part })),
      audio: record.audio,
      questions: record.questions,
      ...(record.groups === undefined ? {} : { question_groups: record.groups }),
      rules: {
        review_ms: record.reviewMs,
        ...(record.interruptLimit === undefined
          ? {}
          : { interrupt_limit: { count: record.interruptLimit, total_ms: 600_000 } }),
      },
    };
  }

  private event(record: AttemptRecord, input: Record<string, unknown>): Response {
    const type = String(input["type"]);
    const seq = Number(input["seq"]);
    const rule = ALLOWED_AFTER[type];
    if (rule === undefined) {
      return problem(422, "VALIDATION_FAILED");
    }
    const seen = record.events.find((e) => e.seq === seq);
    if (seen !== undefined) {
      return seen.type === type
        ? json(200, this.status(record))
        : problem(409, "EVENT_SEQ_CONFLICT");
    }
    if (!rule.from.includes(record.state)) {
      return problem(409, "INVALID_TRANSITION");
    }
    record.events.push({ seq, type });
    if (rule.to !== null) {
      record.state = rule.to;
      if (type === "audio_ended") {
        this.setRemaining(record.reviewMs, record.id);
      }
    }
    return json(200, this.status(record));
  }

  private sync(body: unknown, userId: string): Response {
    const items = ((body as { items?: { attempt_id: string; ops: ResponseOp[] }[] } | null)
      ?.items ?? []) as { attempt_id: string; ops: ResponseOp[] }[];
    return json(200, {
      items: items.map((item) => {
        const record = this.attempts.get(item.attempt_id);
        if (record?.owner !== userId) {
          return { attempt_id: item.attempt_id, status: "not_found", applied: [], rejected: [] };
        }
        if (this.closed(record)) {
          record.aside.push(...item.ops);
          return {
            attempt_id: item.attempt_id,
            status: "already_submitted",
            applied: [],
            rejected: [],
          };
        }
        return {
          attempt_id: item.attempt_id,
          status: "ok",
          ...this.apply(record, item.ops),
          version: record.version,
        };
      }),
    });
  }

  private mediaLinks(body: unknown): Response | null {
    const items = ((body as { items?: { type: string; id: string }[] } | null)?.items ?? []) as {
      type: string;
      id: string;
    }[];
    if (items.length === 0 || !items.every((item) => this.media.has(item.id))) {
      return null;
    }
    return json(200, {
      items: items.map((item) => ({
        url: `https://media.test/${item.id}?sig=${String(this.serverNow())}`,
        expires_at: new Date(this.serverNow() + 600_000).toISOString(),
      })),
    });
  }
}
