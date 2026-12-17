import type { LearningComponents } from "@learn-ielts/api";

import { problemBody } from "./fake-content";

type Schemas = LearningComponents["schemas"];
export type FakePhrase = Schemas["Collocation"];
export type FakeSessionItem = Schemas["CollocationSessionItem"];
type Step = Schemas["SessionStep"];

export const phraseId = (n: number) =>
  `0192e1b4-2a6d-7c80-8f44-6b7a9c4a${String(n).padStart(4, "0")}`;

export function makePhrase(n: number, overrides: Partial<FakePhrase> = {}): FakePhrase {
  return {
    id: phraseId(n),
    phrase: "make progress",
    pattern: "verb_noun",
    meaning: { vi: "ti\u1ebfn b\u1ed9", en: "to improve" },
    topic: null,
    register: null,
    l1_match: "different",
    state: "active",
    stage: "new",
    step: "notice",
    source: "manual",
    memories: [{ memory: "use", enabled: true, due_at: null, reps: 0, lapses: 0 }],
    wrong_pairing: "do progress",
    variants: [],
    note: null,
    contexts: [
      {
        id: `0192e1b4-2a6d-7c80-8f44-6b7a9c4b${String(n).padStart(4, "0")}`,
        sentence: "We made good progress today.",
        source_kind: "manual",
        section_id: null,
        attempt_id: null,
        created_at: "2026-12-17T01:00:00Z",
      },
    ],
    fields: [{ field: "meaning_en", revision: 2 }],
    revision: 3,
    created_at: "2026-12-10T01:00:00Z",
    updated_at: "2026-12-10T01:00:00Z",
    ...overrides,
  };
}

/** What one step shows, as the server builds it: never the phrase where it is typed. */
export function makeSessionItem(
  phrase: FakePhrase,
  step: Step,
  overrides: Partial<FakeSessionItem> = {},
): FakeSessionItem {
  const shows = step === "notice" || step === "produce";
  return {
    collocation_id: phrase.id,
    step,
    is_new: step !== "revisit",
    pattern: phrase.pattern,
    l1_match: phrase.l1_match,
    meaning: phrase.meaning,
    phrase: shows ? phrase.phrase : null,
    sentence:
      step === "notice"
        ? "We made good progress today."
        : step === "recall" || step === "revisit"
          ? "We ____ good ____ today."
          : null,
    choices:
      step === "contrast" && phrase.wrong_pairing !== null
        ? [
            { text: phrase.wrong_pairing, correct: false },
            { text: phrase.phrase, correct: true },
          ]
        : [],
    ...overrides,
  };
}

function reply(status: number, body: unknown): Response {
  return status === 204
    ? new Response(null, { status })
    : new Response(JSON.stringify(body), {
        status,
        headers: {
          "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
        },
      });
}

const problem = (status: number, code: string, errors?: { field: string; code: string }[]) =>
  reply(status, problemBody({ status, code, ...(errors === undefined ? {} : { errors }) }));

const SESSION_ID = "0192e1b4-2a6d-7c80-8f44-6b7a9c4c0001";

/** The collocation routes of the fake server. Refusals are scripted on the gateway. */
export class FakeCollocations {
  phrases: FakePhrase[] = [];
  /** What is left of today's session. */
  session: FakeSessionItem[] = [];
  progress: Schemas["CollocationProgress"] = {
    learning: 0,
    remembered: 0,
    used_in_writing: 0,
    wrong_pairs: [],
  };
  /** The next `createCollocation` finds the phrase saved already. */
  mergeInto: string | null = null;
  /** The next `createCollocation` refuses these fields. */
  refuseNext: { field: string; code: string }[] | null = null;
  /** Fields the next update reports as changed elsewhere. */
  conflictNext: Schemas["CollocationField"] | null = null;
  /** The answers of the next suggestion calls; the last one stays. */
  suggestions: Schemas["CollocationSuggestions"][] = [
    { items: [], pending: false, attribution: null },
  ];
  /** The checks the next `getCollocation` calls report; the last one stays. */
  checks: Schemas["CollocationSentenceCheck"][] = [];
  readonly created: Record<string, unknown>[] = [];
  readonly edits: Record<string, unknown>[][] = [];
  readonly answers: Record<string, unknown>[] = [];
  private readonly deleted = new Map<string, FakePhrase>();

  handle(method: string, url: URL, body: unknown): Response | null {
    const path = url.pathname.replace("/api/v1", "");
    const input = (body ?? {}) as Record<string, unknown>;
    if (path === "/collocations/suggestions") {
      const next = this.suggestions.length > 1 ? this.suggestions.shift() : this.suggestions[0];
      return reply(200, next);
    }
    if (method === "GET" && this.checks.length > 0) {
      const found = this.phrases.find((item) => path === `/collocations/${item.id}`);
      if (found !== undefined) {
        const check = this.checks.length > 1 ? this.checks.shift() : this.checks[0];
        return reply(200, { ...found, sentence_check: check });
      }
    }
    if (path === "/progress/collocations") {
      return reply(200, this.progress);
    }
    if (path === "/collocations") {
      return method === "GET" ? this.list(url) : this.create(input);
    }
    if (path === "/collocations/sessions") {
      return reply(200, {
        id: this.session.length === 0 ? null : SESSION_ID,
        items: this.session,
        new_count: this.session.filter((item) => item.is_new).length,
        revisit_count: this.session.filter((item) => !item.is_new).length,
      });
    }
    if (path === `/collocations/sessions/${SESSION_ID}/answers`) {
      return this.answer(input);
    }
    return this.one(method, path, url, input);
  }

  private list(url: URL): Response {
    const q = url.searchParams.get("q");
    const state = url.searchParams.get("state");
    const pattern = url.searchParams.get("pattern");
    const l1 = url.searchParams.get("l1_match");
    const limit = Number(url.searchParams.get("limit") ?? 20);
    const start = Number(url.searchParams.get("cursor") ?? 0);
    const all = this.phrases.filter(
      (item) =>
        (q === null || item.phrase.includes(q)) &&
        (state === null || item.state === state) &&
        (pattern === null || item.pattern === pattern) &&
        (l1 === null || item.l1_match === l1),
    );
    const items = all.slice(start, start + limit);
    const more = start + items.length < all.length;
    return reply(200, {
      items,
      next_cursor: more ? String(start + items.length) : null,
      has_more: more,
    });
  }

  private create(input: Record<string, unknown>): Response {
    this.created.push(input);
    if (this.refuseNext !== null) {
      const errors = this.refuseNext;
      this.refuseNext = null;
      return problem(422, "VALIDATION_FAILED", errors);
    }
    if (this.mergeInto !== null) {
      const found = this.phrases.find((item) => item.id === this.mergeInto) ?? makePhrase(1);
      return reply(200, { collocation: found, merged_into: found.id });
    }
    const phrase = makePhrase(900 + this.created.length, { phrase: String(input["phrase"]) });
    this.phrases.unshift(phrase);
    return reply(201, phrase);
  }

  private answer(input: Record<string, unknown>): Response {
    this.answers.push(input);
    const at = this.session.findIndex((item) => item.collocation_id === input["collocation_id"]);
    const item = this.session[at];
    const phrase = this.phrases.find((entry) => entry.id === input["collocation_id"]);
    if (item === undefined || phrase === undefined) {
      return problem(404, "NOT_FOUND");
    }
    if (item.step !== input["step"]) {
      return problem(409, "WRONG_STEP");
    }
    const value = String(input["value"]);
    let correct = true;
    let accepted: string[] = [];
    let feedback: string | null = null;
    let next: Step | null;
    if (item.step === "notice") {
      next = "contrast";
    } else if (item.step === "contrast") {
      correct = phrase.wrong_pairing === null || value === phrase.phrase;
      accepted = [phrase.phrase];
      next = "recall";
    } else if (item.step === "recall" || item.step === "revisit") {
      accepted = [phrase.phrase, ...phrase.variants];
      correct = accepted.includes(value.trim().toLowerCase());
      if (!correct && value.trim().toLowerCase() === "make progres") {
        feedback = "CLOSE_SPELLING";
      }
      next = item.step === "revisit" ? null : correct ? "produce" : "recall";
    } else {
      correct = value.includes("progress");
      feedback = correct ? null : "PHRASE_MISSING";
      next = correct ? null : "produce";
    }
    const following = next === null ? null : makeSessionItem(phrase, next);
    if (following === null) {
      this.session.splice(at, 1);
    } else {
      this.session[at] = following;
    }
    return reply(200, {
      correct,
      accepted,
      feedback,
      next: following,
      session_done: this.session.length === 0,
    });
  }

  private one(
    method: string,
    path: string,
    url: URL,
    input: Record<string, unknown>,
  ): Response | null {
    const match = /^\/collocations\/([^/]+)(?:\/([a-z-]+))?$/.exec(path);
    if (match === null) {
      return null;
    }
    const [, id = "", action] = match;
    if (action === "restore") {
      const gone = this.deleted.get(id);
      if (gone === undefined) {
        return problem(404, "NOT_FOUND");
      }
      this.phrases.unshift(gone);
      this.deleted.delete(id);
      return reply(200, gone);
    }
    const found = this.phrases.find((item) => item.id === id);
    if (found === undefined) {
      return problem(404, "NOT_FOUND");
    }
    if (method === "GET") {
      return reply(200, found);
    }
    if (method === "DELETE") {
      if (url.searchParams.get("revision") !== String(found.revision)) {
        return problem(409, "DELETED_BUT_EDITED");
      }
      this.phrases = this.phrases.filter((item) => item !== found);
      this.deleted.set(id, found);
      return reply(204, null);
    }
    return this.update(found, input["ops"] as Record<string, unknown>[]);
  }

  private update(phrase: FakePhrase, ops: Record<string, unknown>[]): Response {
    this.edits.push(ops);
    const conflicts: { field: string; current_revision: number }[] = [];
    for (const op of ops) {
      const field = op["field"] as Schemas["CollocationField"];
      let info = phrase.fields.find((item) => item.field === field);
      if (info === undefined) {
        info = { field, revision: 0 };
        phrase.fields.push(info);
      }
      if (this.conflictNext === field) {
        this.conflictNext = null;
        info.revision += 1;
      }
      if (op["base_revision"] !== info.revision) {
        conflicts.push({ field, current_revision: info.revision });
        continue;
      }
      info.revision += 1;
      if (field === "meaning_en" || field === "meaning_vi") {
        phrase.meaning[field === "meaning_en" ? "en" : "vi"] = op["value"] as string | null;
      } else {
        Object.assign(phrase, { [field]: op["value"] });
      }
    }
    return reply(200, { collocation: phrase, conflicts });
  }
}
