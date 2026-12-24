import type { LearningComponents } from "@learn-ielts/api";

import { problemBody } from "./fake-content";

type Schemas = LearningComponents["schemas"];
export type FakeCard = Schemas["Card"];
export type FakeReviewItem = Schemas["ReviewItem"];
export type FakeGameItem = Schemas["GameItem"];
export type FakeLookup = Schemas["DictionaryLookup"];
export type FakeClip = Schemas["WordClip"];
export type FakeSync = Schemas["SyncReviewsResult"];
type Op = Schemas["ReviewInput"] | Schemas["ReviewUndoInput"];

const ID = "0192e1b4-2a6d-7c80-8f44-";
export const cardId = (n: number) => `${ID}6b7a9c2a${String(n).padStart(4, "0")}`;

export const SOON = {
  again: "2026-12-17T01:10:00Z",
  hard: "2026-12-17T03:00:00Z",
  good: "2026-12-20T01:00:00Z",
  easy: "2026-12-26T01:00:00Z",
};

export function makeItem(
  n: number,
  overrides: Partial<FakeReviewItem> = {},
  face: Partial<Schemas["CardFace"]> = {},
): FakeReviewItem {
  return {
    card_id: cardId(n),
    memory: "read",
    is_new: false,
    game: "flashcard",
    face: {
      headword: `word${String(n)}`,
      pos: "noun",
      ipa_uk: null,
      ipa_us: null,
      meaning: { vi: null, en: `meaning ${String(n)}` },
      sentence: null,
      audio_uk_url: null,
      audio_us_url: null,
      image_url: null,
      ai_fields: [],
      ...face,
    },
    next_due: SOON,
    choices: [],
    synonyms: [],
    ...overrides,
  };
}

export const choicesFor = (right: string) =>
  [right, "other", "third", "fourth"].map((text) => ({ text, correct: text === right }));

export function makeSoundItem(n: number, overrides: Partial<FakeReviewItem> = {}): FakeReviewItem {
  return makeItem(
    n,
    {
      memory: "listen",
      game: "catch_sound",
      choices: choicesFor(`word${String(n)}`),
      ...overrides,
    },
    { audio_uk_url: `https://media.example.test/${String(n)}.mp3` },
  );
}

export function makeGameItem(n: number, overrides: Partial<FakeGameItem> = {}): FakeGameItem {
  return {
    card_id: cardId(n),
    memory: "listen",
    headword: `word${String(n)}`,
    pos: "noun",
    meaning: { vi: null, en: `meaning ${String(n)}` },
    ipa_uk: null,
    ipa_us: null,
    sentence: null,
    audio_uk_url: `https://media.example.test/${String(n)}.mp3`,
    audio_us_url: null,
    choices: choicesFor(`word${String(n)}`),
    synonyms: [],
    ...overrides,
  };
}

export function makeCard(n: number, overrides: Partial<FakeCard> = {}): FakeCard {
  return {
    id: cardId(n),
    headword: `word${String(n)}`,
    pos: "noun",
    meaning: { vi: null, en: `meaning ${String(n)}` },
    state: "active",
    stage: "new",
    needs_check: false,
    memories: [
      { memory: "read", enabled: true, due_at: "2026-12-20T01:00:00Z", reps: 1, lapses: 0 },
      { memory: "use", enabled: false, due_at: null, reps: 0, lapses: 0 },
    ],
    ipa_uk: null,
    ipa_us: null,
    word_family: [],
    paraphrases: [],
    collocations: [],
    topic: null,
    cefr: null,
    note: null,
    image_url: null,
    audio_uk_url: null,
    audio_us_url: null,
    contexts: [],
    fields: [{ field: "meaning_en", source: "original", revision: 2, can_restore: false }],
    cambridge_checked_at: null,
    autofill: "idle",
    revision: 3,
    created_at: "2026-12-10T01:00:00Z",
    updated_at: "2026-12-10T01:00:00Z",
    ...overrides,
  };
}

export type FakeDeckSummary = Schemas["DeckSummary"];
export type FakeDeckItem = Schemas["DeckItem"];
export type FakeProgress = Schemas["VocabProgress"];

export interface FakeDeck {
  summary: Omit<FakeDeckSummary, "word_count" | "in_my_cards_count">;
  items: FakeDeckItem[];
}

export const deckId = (n: number) => `${ID}6b7a9c6a${String(n).padStart(4, "0")}`;

export function makeDeckItem(n: number, overrides: Partial<FakeDeckItem> = {}): FakeDeckItem {
  return {
    item_id: `${ID}6b7a9c6b${String(n).padStart(4, "0")}`,
    headword: `deckword${String(n)}`,
    pos: "noun",
    meaning: { vi: null, en: `deck meaning ${String(n)}` },
    card_id: null,
    ...overrides,
  };
}

export function makeDeck(
  n: number,
  summary: Partial<FakeDeck["summary"]> = {},
  items: FakeDeckItem[] = [],
): FakeDeck {
  return {
    summary: {
      id: deckId(n),
      title: `Deck ${String(n)}`,
      kind: "user",
      visibility: "private",
      ...summary,
    },
    items,
  };
}

const summaryOf = (deck: FakeDeck): FakeDeckSummary => ({
  ...deck.summary,
  word_count: deck.items.length,
  in_my_cards_count: deck.items.filter((item) => item.card_id !== null).length,
});

export const EMPTY_PROGRESS: FakeProgress = {
  states: { new: 0, learning: 0, review: 0, known: 0, suspended: 0 },
  retention_30d: { reviews: 0, rate: null },
  by_memory: [],
  read_not_heard_count: 0,
  weak_topics: [],
  forecast: [],
};

export const EXAMPLE_LOOKUP: FakeLookup = {
  query: "curator",
  entries: [
    {
      headword: "curator",
      pos: "noun",
      ipa_uk: "kjʊəˈreɪtə",
      ipa_us: null,
      senses: [
        {
          sense_id: `${ID}6b7a9c2b0001`,
          meaning: { vi: null, en: "a person who looks after a museum collection" },
          examples: ["The curator opened the new gallery."],
          cefr: "C1",
        },
      ],
      word_family: [],
      cambridge_url: "https://dictionary.cambridge.org/dictionary/english/curator",
    },
  ],
  suggestions: [],
  attribution: [
    { source: "Example Open Dictionary", licence: "CC BY-SA 4.0", url: "https://example.test/l" },
  ],
};

export function makeClip(n: number, overrides: Partial<FakeClip> = {}): FakeClip {
  return {
    section_id: `${ID}6b7a9c3a${String(n).padStart(4, "0")}`,
    version_id: `${ID}6b7a9c3b${String(n).padStart(4, "0")}`,
    sentence_id: `${ID}6b7a9c3c${String(n).padStart(4, "0")}`,
    test_title: `Test ${String(n)}`,
    text: `Sentence ${String(n)} says word1 clearly.`,
    accent: "british",
    audio_url: `https://media.example.test/part${String(n)}.mp3`,
    expires_at: "2099-01-01T00:00:00Z",
    start_ms: n * 10_000,
    end_ms: n * 10_000 + 3000,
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

const problem = (status: number, code: string) => reply(status, problemBody({ status, code }));

/** The vocabulary routes of the fake server. Refusals are scripted on the gateway. */
export class FakeVocabulary {
  queue: FakeReviewItem[] = [];
  spreadDays = 0;
  round: FakeGameItem[] = [];
  lookups = new Map<string, FakeLookup>();
  cards: FakeCard[] = [];
  /** The next `createCard` answers that the meaning already had this card. */
  mergeInto: string | null = null;
  clips: FakeClip[] = [];
  decks: FakeDeck[] = [];
  readonly deckCalls: { method: string; path: string; body: unknown }[] = [];
  progress: FakeProgress = EMPTY_PROGRESS;
  youglishAllowed = true;
  /** Previews asked for, as sent. */
  readonly imports: Schemas["CardImportRequest"][] = [];
  readonly commits: { importId: string; body: Record<string, unknown> }[] = [];
  /** The rows of the next previews, one list per call; the last one stays. */
  previews: Schemas["CardImportRow"][][] = [];
  readonly savedContexts: { body: Record<string, unknown>; cardId: string }[] = [];
  readonly created: Record<string, unknown>[] = [];
  readonly edits: Record<string, unknown>[][] = [];
  readonly stateCalls: Record<string, unknown>[] = [];
  /** Fields the next update reports as changed elsewhere. */
  conflictNext: Schemas["CardField"] | null = null;
  readonly synced: Op[][] = [];
  syncAnswer: (items: Op[]) => Omit<FakeSync, "states"> = (items) => ({
    applied: items.map((item) => item.op_id),
    duplicates: [],
    rejected: [],
  });
  /** The `states` of the next sync answers. */
  syncStates: (items: Op[]) => FakeSync["states"] = () => [];
  /** The `sent_at` of every review sync. */
  readonly sentAt: (string | undefined)[] = [];
  private readonly deleted = new Map<string, FakeCard>();

  get sentOps(): Op[] {
    return this.synced.flat();
  }

  handle(method: string, url: URL, body: unknown): Response | null {
    const path = url.pathname.replace("/api/v1", "");
    const input = (body ?? {}) as Record<string, unknown>;
    if (path === "/reviews/queue") {
      const items = this.queue;
      return reply(200, {
        items,
        new_count: items.filter((item) => item.is_new).length,
        due_count: items.filter((item) => !item.is_new).length,
        spread_days: this.spreadDays,
        estimated_minutes: items.length === 0 ? 0 : 9,
      });
    }
    if (path === "/sync/reviews") {
      const items = input["items"] as Op[];
      this.synced.push(items);
      const answer = this.syncAnswer(items);
      const applied = new Set(answer.applied);
      // What the server took is no longer due.
      this.queue = this.queue.filter(
        (item) =>
          !items.some(
            (op) =>
              "card_id" in op &&
              applied.has(op.op_id) &&
              op.card_id === item.card_id &&
              op.memory === item.memory,
          ),
      );
      this.sentAt.push(input["sent_at"] as string | undefined);
      return reply(200, { ...answer, states: this.syncStates(items) });
    }
    if (/^\/games\/[a-z_]+\/rounds$/.test(path)) {
      return this.round.length === 0
        ? problem(404, "NOT_ENOUGH_CARDS")
        : reply(200, { items: this.round });
    }
    if (path === "/progress/vocab") {
      return reply(200, this.progress);
    }
    if (path === "/decks" || path.startsWith("/decks/")) {
      return this.deck(method, path, url, input);
    }
    if (path === "/dictionary/lookup") {
      const q = url.searchParams.get("q") ?? "";
      return reply(
        200,
        this.lookups.get(q) ?? { query: q, entries: [], suggestions: [], attribution: [] },
      );
    }
    if (path === "/cards/imports") {
      this.imports.push(input as unknown as Schemas["CardImportRequest"]);
      const rows = (this.previews.length > 1 ? this.previews.shift() : this.previews[0]) ?? [];
      const count = (status: string) => rows.filter((row) => row.status === status).length;
      return reply(201, {
        import_id: `${ID}6b7a9c5a${String(this.imports.length).padStart(4, "0")}`,
        expires_at: "2099-01-01T00:00:00Z",
        new_count: count("new"),
        dup_count: count("dup"),
        error_count: count("error"),
        rows,
      });
    }
    const commit = /^\/cards\/imports\/([^/]+)\/commit$/.exec(path);
    if (commit !== null) {
      this.commits.push({ importId: commit[1] ?? "", body: input });
      return reply(200, { created: 2, merged: 1, skipped: 1 });
    }
    if (path === "/cards") {
      return method === "GET" ? this.list(url) : this.create(input);
    }
    return this.card(method, path, url, input);
  }

  private deck(method: string, path: string, url: URL, input: Record<string, unknown>): Response {
    if (method !== "GET") {
      this.deckCalls.push({ method, path, body: input });
    }
    const start = Number(url.searchParams.get("cursor") ?? 0);
    const limit = Number(url.searchParams.get("limit") ?? 20);
    const page = <T>(all: T[]) => {
      const items = all.slice(start, start + limit);
      const more = start + items.length < all.length;
      return { items, next_cursor: more ? String(start + items.length) : null, has_more: more };
    };
    if (path === "/decks") {
      if (method === "GET") {
        return reply(200, page(this.decks.map(summaryOf)));
      }
      const deck = makeDeck(800 + this.decks.length, {
        title: String(input["title"]),
        visibility: input["visibility"] as FakeDeckSummary["visibility"],
      });
      this.decks.push(deck);
      return reply(201, summaryOf(deck));
    }
    const [, , id = "", action] = path.split("/");
    const deck = this.decks.find((item) => item.summary.id === id);
    if (deck === undefined) {
      return problem(404, "NOT_FOUND");
    }
    if (action === "add") {
      const wanted = input["item_ids"] as string[] | undefined;
      const chosen = deck.items.filter((item) => wanted?.includes(item.item_id) ?? true);
      const added = chosen.filter((item) => item.card_id === null);
      for (const [at, item] of added.entries()) {
        item.card_id = cardId(700 + at);
      }
      return reply(200, { added: added.length, already_had: chosen.length - added.length });
    }
    if (method === "GET") {
      const { items, ...rest } = page(deck.items);
      return reply(200, { deck: summaryOf(deck), items, ...rest });
    }
    if (method === "DELETE") {
      this.decks = this.decks.filter((item) => item !== deck);
      return reply(204, null);
    }
    const removed = (input["remove_item_ids"] as string[] | undefined) ?? [];
    deck.items = deck.items.filter((item) => !removed.includes(item.item_id));
    for (const card of (input["add_card_ids"] as string[] | undefined) ?? []) {
      const found = this.cards.find((item) => item.id === card);
      deck.items.push(
        makeDeckItem(500 + deck.items.length, {
          headword: found?.headword ?? "unknown",
          card_id: card,
        }),
      );
    }
    if (typeof input["title"] === "string") {
      deck.summary.title = input["title"];
    }
    if (typeof input["visibility"] === "string") {
      deck.summary.visibility = input["visibility"] as FakeDeckSummary["visibility"];
    }
    return reply(200, summaryOf(deck));
  }

  private list(url: URL): Response {
    const q = url.searchParams.get("q");
    const state = url.searchParams.get("state");
    const check = url.searchParams.get("needs_check");
    const limit = Number(url.searchParams.get("limit") ?? 20);
    const start = Number(url.searchParams.get("cursor") ?? 0);
    const all = this.cards.filter(
      (item) =>
        (q === null || item.headword.includes(q)) &&
        (state === null || item.state === state) &&
        (check === null || String(item.needs_check) === check),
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
    if (this.mergeInto !== null) {
      const card = this.cards.find((item) => item.id === this.mergeInto) ?? makeCard(1);
      return reply(200, { card, merged_into: card.id });
    }
    const card = makeCard(900 + this.created.length, { headword: String(input["headword"]) });
    this.cards.unshift(card);
    return reply(201, card);
  }

  private card(
    method: string,
    path: string,
    url: URL,
    input: Record<string, unknown>,
  ): Response | null {
    const match = /^\/cards\/([^/]+)(?:\/([a-z-]+))?$/.exec(path);
    if (match === null) {
      return null;
    }
    const [, id = "", action] = match;
    if (action === "restore") {
      const gone = this.deleted.get(id);
      if (gone === undefined) {
        return problem(404, "NOT_FOUND");
      }
      this.cards.unshift(gone);
      this.deleted.delete(id);
      return reply(200, gone);
    }
    const card = this.cards.find((item) => item.id === id);
    if (card === undefined) {
      return problem(404, "NOT_FOUND");
    }
    if (action === "clips") {
      return reply(200, { items: this.clips, youglish_allowed: this.youglishAllowed });
    }
    if (action === "contexts") {
      this.savedContexts.push({ body: input, cardId: id });
      card.contexts.push({
        id: `${ID}6b7a9c3d${String(card.contexts.length).padStart(4, "0")}`,
        sentence: String(input["sentence"]),
        source_kind: input["source_kind"] as FakeCard["contexts"][number]["source_kind"],
        section_id: (input["section_id"] as string | undefined) ?? null,
        attempt_id: (input["attempt_id"] as string | undefined) ?? null,
        created_at: "2026-12-17T02:00:00Z",
      });
      return reply(201, card);
    }
    if (action === "autofill") {
      card.autofill = "pending";
      return reply(202, { state: "pending" });
    }
    if (action === "state") {
      this.stateCalls.push(input);
      if (typeof input["state"] === "string") {
        card.state = input["state"] as FakeCard["state"];
      }
      if (typeof input["use_memory"] === "boolean") {
        for (const memory of card.memories) {
          if (memory.memory === "use") {
            memory.enabled = input["use_memory"];
          }
        }
      }
      return reply(200, card);
    }
    if (action === "verify-cambridge") {
      card.cambridge_checked_at = input["verified"] === true ? "2026-12-17T02:00:00Z" : null;
      return reply(200, card);
    }
    if (method === "GET") {
      return reply(200, card);
    }
    if (method === "DELETE") {
      if (url.searchParams.get("revision") !== String(card.revision)) {
        return problem(409, "DELETED_BUT_EDITED");
      }
      this.cards = this.cards.filter((item) => item !== card);
      this.deleted.set(id, card);
      return reply(204, null);
    }
    return this.update(card, input["ops"] as Record<string, unknown>[]);
  }

  private update(card: FakeCard, ops: Record<string, unknown>[]): Response {
    this.edits.push(ops);
    const conflicts: Schemas["CardConflict"][] = [];
    for (const op of ops) {
      const field = op["field"] as Schemas["CardField"];
      let info = card.fields.find((item) => item.field === field);
      if (info === undefined) {
        info = { field, source: "user", revision: 0, can_restore: false };
        card.fields.push(info);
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
      info.source = "user";
      info.can_restore = op["restore_previous"] !== true;
      const value = op["restore_previous"] === true ? "restored" : op["value"];
      if (field === "meaning_en" || field === "meaning_vi") {
        card.meaning[field === "meaning_en" ? "en" : "vi"] = value as string | null;
      } else {
        Object.assign(card, { [field]: value });
      }
    }
    return reply(200, { card, conflicts });
  }
}
