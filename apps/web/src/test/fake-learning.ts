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
  readonly savedDiagnoses: { questionId: string; body: Record<string, unknown> }[] = [];
  readonly suggestions: { questionId: string; body: Record<string, unknown> }[] = [];
  readonly dictations: Record<string, unknown>[] = [];
  readonly activity: Record<string, unknown>[] = [];
  private readonly diagnosisByOp = new Map<string, Schemas["Diagnosis"]>();
  private readonly dictationByOp = new Set<string>();

  seedQueue(items: Schemas["DiagnosisQueueItem"][], remaining = 0): void {
    this.queue = { limit: 5, queue: items, remaining };
  }

  handle(method: string, url: URL, body: unknown): Response | null {
    const input = (body ?? {}) as Record<string, unknown>;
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
      if (this.transcriptFailure !== null) {
        return problem(this.transcriptFailure.status, this.transcriptFailure.code);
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
