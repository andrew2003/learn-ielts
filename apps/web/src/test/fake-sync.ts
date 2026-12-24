import type { LearningComponents } from "@learn-ielts/api";

import { problemBody } from "./fake-content";
import { cardId, makeCard } from "./fake-vocabulary";
import type { FakeCard, FakeVocabulary } from "./fake-vocabulary";

type Schemas = LearningComponents["schemas"];
type Op = Schemas["SyncOp"];
type Result = Schemas["SyncResult"];
export type FakeOp = Op;
export type FakePackTopic = Schemas["SyncPack"]["grammar"][number];
export type FakePattern = Schemas["ErrorPatternDetail"];
export type FakeOfflineExercise = Schemas["OfflineExercise"];

export function makeOfflineExercise(
  n: number,
  overrides: Partial<FakeOfflineExercise> = {},
): FakeOfflineExercise {
  return {
    exercise_id: `0192e1b4-2a6d-7c80-8f44-6b7a9c8e${String(n).padStart(4, "0")}`,
    kind: "fill_blank",
    instruction: { vi: null, en: `Fill the gap ${String(n)}` },
    text: `She ___ home ${String(n)}.`,
    options: [],
    pieces: [],
    origin: "ai_checked",
    accepted: ["walks"],
    explanation: { vi: null, en: "Third person adds -s." },
    ...overrides,
  };
}

export function makeTopic(
  code: string,
  exercises: FakeOfflineExercise[] = [makeOfflineExercise(1)],
): FakePackTopic {
  return {
    topic_code: code,
    lesson: {
      topic_code: code,
      version: 1,
      level: 1,
      title: { vi: null, en: `Topic ${code}` },
      origin: "ai_checked",
      examples: [
        { sentence: "The museum opens at nine.", translation_vi: null, from_your_work: false },
      ],
      rule: { vi: null, en: "Add -s after he, she and it." },
      common_mistakes: [
        { wrong: "She walk.", right: "She walks.", note: { vi: null, en: "Add -s." } },
      ],
      use_task: { vi: null, en: "Write one sentence." },
      sources: [],
    },
    exercises,
  };
}

const reply = (status: number, body: unknown, headers: Record<string, string> = {}): Response =>
  new Response(status === 204 || status === 304 ? null : JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
      ...headers,
    },
  });

const problem = (status: number, code: string) => reply(status, problemBody({ status, code }));

const fieldOf = (card: FakeCard, field: Schemas["CardField"]) => {
  let info = card.fields.find((item) => item.field === field);
  if (info === undefined) {
    info = { field, source: "user", revision: 0, can_restore: false };
    card.fields.push(info);
  }
  return info;
};

function setField(card: FakeCard, field: Schemas["CardField"], value: unknown): void {
  if (field === "meaning_en" || field === "meaning_vi") {
    card.meaning[field === "meaning_en" ? "en" : "vi"] = value as string | null;
  } else {
    Object.assign(card, { [field]: value });
  }
}

function hash(text: string): string {
  let value = 0;
  for (const char of text) {
    value = (value * 31 + char.charCodeAt(0)) | 0;
  }
  return `"${String(value)}"`;
}

/** The offline sync routes of the fake server, on the same cards as `FakeVocabulary`. */
export class FakeSyncServer {
  grammar: FakePackTopic[] = [];
  errors: FakePattern[] = [];
  examOpen = false;
  /** The op ids the next pushes refuse, with the code. */
  readonly refuse = new Map<string, "FUTURE_TIME" | "NOT_FOUND" | "INVALID">();
  /** Refuses every op of this kind until removed. */
  refuseKind: { op: Op["op"]; code: "FUTURE_TIME" | "NOT_FOUND" | "INVALID" } | null = null;
  /** Every body pushed, in order. */
  readonly pushes: { ops: Op[]; sent_at: string | undefined; key: string | null }[] = [];
  /** `op_id`s the server applied, once each. */
  readonly applied: string[] = [];
  readonly grammarAnswers: Schemas["SyncGrammarAnswer"][] = [];
  packCalls = 0;
  private readonly outcomes = new Map<string, Partial<Result>>();
  private readonly aliases = new Map<string, string>();
  private readonly deleted = new Map<string, FakeCard>();
  private readonly changes: { seq: number; cardId: string }[] = [];
  private seq = 0;

  constructor(private readonly vocabulary: FakeVocabulary) {}

  private find(id: string): FakeCard | undefined {
    return this.vocabulary.cards.find((card) => card.id === id);
  }

  private bump(card: FakeCard): void {
    card.revision += 1;
    this.note(card.id);
  }

  note(id: string): void {
    this.seq += 1;
    const at = this.changes.findIndex((change) => change.cardId === id);
    if (at >= 0) {
      this.changes.splice(at, 1);
    }
    this.changes.push({ seq: this.seq, cardId: id });
  }

  /** Another device edits a field while this one is offline. */
  editElsewhere(id: string, field: Schemas["CardField"], value: unknown): void {
    const card = this.find(id);
    if (card === undefined) {
      throw new Error("No such card.");
    }
    setField(card, field, value);
    fieldOf(card, field).revision += 1;
    this.bump(card);
  }

  deleteElsewhere(id: string): void {
    const card = this.find(id);
    if (card !== undefined) {
      this.vocabulary.cards = this.vocabulary.cards.filter((item) => item !== card);
      this.deleted.set(id, card);
      this.bump(card);
    }
  }

  private pack(): Schemas["SyncPack"] {
    return {
      generated_at: "2026-12-24T08:30:00Z",
      cursor: String(this.seq),
      cards: structuredClone(this.vocabulary.cards.slice(0, 200)),
      grammar: structuredClone(this.grammar),
      errors: structuredClone(this.errors),
    };
  }

  handle(method: string, url: URL, body: unknown, headers: Headers): Response | null {
    const path = url.pathname.replace("/api/v1", "");
    if (path === "/sync/pack") {
      this.packCalls += 1;
      if (this.examOpen) {
        return problem(409, "EXAM_IN_PROGRESS");
      }
      const pack = this.pack();
      const etag = hash(JSON.stringify({ ...pack, generated_at: "", cursor: "" }));
      return headers.get("If-None-Match") === etag
        ? reply(304, null, { ETag: etag })
        : reply(200, pack, { ETag: etag });
    }
    if (path !== "/sync/changes") {
      return null;
    }
    if (this.examOpen) {
      return problem(409, "EXAM_IN_PROGRESS");
    }
    if (method === "GET") {
      return this.feed(url);
    }
    const input = body as { ops: Op[]; sent_at?: string };
    this.pushes.push({
      ops: structuredClone(input.ops),
      sent_at: input.sent_at,
      key: headers.get("Idempotency-Key"),
    });
    return reply(200, this.push(input.ops));
  }

  private feed(url: URL): Response {
    const since = Number(url.searchParams.get("since") ?? 0);
    const limit = Number(url.searchParams.get("limit") ?? 100);
    const after = this.changes.filter((change) => change.seq > since);
    const page = after.slice(0, limit);
    return reply(200, {
      changes: page.map((change) => {
        const card = this.find(change.cardId);
        return card === undefined
          ? { kind: "card_deleted", card_id: change.cardId }
          : { kind: "card_upserted", card: structuredClone(card) };
      }),
      next: String(page.at(-1)?.seq ?? since),
      has_more: after.length > page.length,
    });
  }

  private push(ops: Op[]): Result {
    const result: Result = {
      applied: [],
      duplicates: [],
      conflicts: [],
      rejected: [],
      merged: [],
    };
    for (const op of ops) {
      const kept = this.outcomes.get(op.op_id);
      if (kept !== undefined) {
        result.duplicates.push(op.op_id);
        result.conflicts.push(...(kept.conflicts ?? []));
        result.merged.push(...(kept.merged ?? []));
        continue;
      }
      const code =
        this.refuse.get(op.op_id) ??
        (this.refuseKind?.op === op.op ? this.refuseKind.code : undefined);
      if (code !== undefined) {
        this.refuse.delete(op.op_id);
        result.rejected.push({ op_id: op.op_id, code });
        continue;
      }
      const outcome = this.apply(op);
      if (outcome === null) {
        result.rejected.push({ op_id: op.op_id, code: "NOT_FOUND" });
        continue;
      }
      this.outcomes.set(op.op_id, outcome);
      this.applied.push(op.op_id);
      result.applied.push(op.op_id);
      result.conflicts.push(...(outcome.conflicts ?? []));
      result.merged.push(...(outcome.merged ?? []));
    }
    return result;
  }

  private apply(op: Op): Partial<Result> | null {
    if (op.op === "grammar_answer") {
      this.grammarAnswers.push(op);
      return {};
    }
    if (op.op === "card_create") {
      const request = op.card;
      const meaning = request.meaning_en ?? request.meaning_vi ?? null;
      const same = this.vocabulary.cards.find(
        (card) =>
          card.headword === request.headword &&
          (card.meaning.en === meaning || card.meaning.vi === meaning),
      );
      if (same !== undefined) {
        this.aliases.set(op.card_id, same.id);
        this.note(same.id);
        return { merged: [{ op_id: op.op_id, card_id: op.card_id, merged_into: same.id }] };
      }
      const card = makeCard(0, {
        id: op.card_id,
        headword: request.headword,
        meaning: { vi: request.meaning_vi ?? null, en: request.meaning_en ?? null },
        fields: [],
        revision: 1,
        memories: [{ memory: "read", enabled: true, due_at: null, reps: 0, lapses: 0 }],
      });
      this.vocabulary.cards.unshift(card);
      this.note(card.id);
      return {};
    }
    const id = this.aliases.get(op.card_id) ?? op.card_id;
    if (op.op === "card_delete") {
      if (this.aliases.has(op.card_id) || this.deleted.has(id)) {
        return {};
      }
      const card = this.find(id);
      if (card === undefined) {
        return null;
      }
      if (card.revision !== op.base_revision) {
        return {
          conflicts: [{ op_id: op.op_id, card_id: id, kind: "deleted_but_edited", fields: [] }],
        };
      }
      this.deleteElsewhere(id);
      return {};
    }
    const gone = this.deleted.get(id);
    if (gone !== undefined) {
      this.deleted.delete(id);
      this.vocabulary.cards.unshift(gone);
    }
    const card = this.find(id);
    if (card === undefined) {
      return null;
    }
    const fields: Schemas["CardConflict"][] = [];
    let changed = false;
    for (const edit of op.edits) {
      const info = fieldOf(card, edit.field);
      if (edit.base_revision !== info.revision) {
        fields.push({ field: edit.field, current_revision: info.revision });
        continue;
      }
      info.revision += 1;
      setField(card, edit.field, edit.value);
      changed = true;
    }
    if (changed || gone !== undefined) {
      this.bump(card);
    }
    const kind = gone !== undefined ? "deleted_but_edited" : fields.length > 0 ? "field" : null;
    return kind === null ? {} : { conflicts: [{ op_id: op.op_id, card_id: id, kind, fields }] };
  }
}

export { cardId };
