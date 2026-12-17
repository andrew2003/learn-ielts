import { readFileSync } from "node:fs";
import { parse } from "yaml";
import { describe, expect, expectTypeOf, it } from "vitest";
import { specFilePath } from "./files.ts";
import type { LearningPaths } from "./index.ts";

type JsonObject = Record<string, unknown>;

const document = parse(readFileSync(specFilePath("learning"), "utf8")) as JsonObject;

/** method, path, operationId, and whether the answer carries a word meaning (locked in an exam). */
const OPERATIONS: readonly [string, string, string, boolean][] = [
  ["get", "/api/v1/dictionary/lookup", "lookupWord", true],
  ["get", "/api/v1/cards", "listCards", true],
  ["post", "/api/v1/cards", "createCard", true],
  ["get", "/api/v1/cards/{card_id}", "getCard", true],
  ["patch", "/api/v1/cards/{card_id}", "updateCard", true],
  ["delete", "/api/v1/cards/{card_id}", "deleteCard", false],
  ["post", "/api/v1/cards/{card_id}/restore", "restoreCard", true],
  ["post", "/api/v1/cards/{card_id}/contexts", "addCardContext", true],
  ["post", "/api/v1/cards/{card_id}/state", "setCardState", true],
  ["post", "/api/v1/cards/{card_id}/verify-cambridge", "verifyCardWithCambridge", true],
  ["post", "/api/v1/cards/{card_id}/autofill", "autofillCard", false],
  ["get", "/api/v1/cards/{card_id}/clips", "getCardClips", true],
  ["post", "/api/v1/cards/imports", "previewCardImport", false],
  ["post", "/api/v1/cards/imports/{import_id}/commit", "commitCardImport", false],
  ["get", "/api/v1/reviews/queue", "getReviewQueue", true],
  ["post", "/api/v1/sync/reviews", "syncReviews", false],
  ["get", "/api/v1/decks", "listDecks", false],
  ["post", "/api/v1/decks", "createDeck", false],
  ["get", "/api/v1/decks/{deck_id}", "getDeck", true],
  ["patch", "/api/v1/decks/{deck_id}", "updateDeck", false],
  ["delete", "/api/v1/decks/{deck_id}", "deleteDeck", false],
  ["post", "/api/v1/decks/{deck_id}/add", "addDeckCards", false],
  ["post", "/api/v1/games/{kind}/rounds", "startGameRound", true],
  ["get", "/api/v1/progress/vocab", "getVocabProgress", false],
  ["get", "/api/v1/collocations", "listCollocations", true],
  ["post", "/api/v1/collocations", "createCollocation", true],
  ["get", "/api/v1/collocations/{collocation_id}", "getCollocation", true],
  ["patch", "/api/v1/collocations/{collocation_id}", "updateCollocation", true],
  ["delete", "/api/v1/collocations/{collocation_id}", "deleteCollocation", false],
  ["post", "/api/v1/collocations/{collocation_id}/restore", "restoreCollocation", true],
  ["get", "/api/v1/collocations/suggestions", "listCollocationSuggestions", true],
  ["post", "/api/v1/collocations/sessions", "startCollocationSession", true],
  ["post", "/api/v1/collocations/sessions/{session_id}/answers", "answerCollocationStep", true],
  ["get", "/api/v1/progress/collocations", "getCollocationProgress", false],
];

function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function at(value: unknown, ...keys: string[]): unknown {
  return keys.reduce<unknown>((node, key) => (isObject(node) ? node[key] : undefined), value);
}

function resolve(value: unknown): unknown {
  const ref = at(value, "$ref");
  return typeof ref === "string" ? at(document, ...ref.replace(/^#\//, "").split("/")) : value;
}

function operation(method: string, path: string): unknown {
  return at(document, "paths", path, method);
}

function requestSchema(method: string, path: string): unknown {
  return resolve(
    at(operation(method, path), "requestBody", "content", "application/json", "schema"),
  );
}

/** Where a schema (or anything it refers to) declares a `default`. */
function defaultsIn(node: unknown, where: string, seen = new Set<unknown>()): string[] {
  const target = resolve(node);
  if (Array.isArray(target)) {
    return (target as unknown[]).flatMap((item, index) =>
      defaultsIn(item, `${where}/${String(index)}`, seen),
    );
  }
  if (!isObject(target) || seen.has(target)) {
    return [];
  }
  seen.add(target);
  return Object.entries(target).flatMap(([key, value]) => {
    if (key === "example" || key === "examples") {
      return [];
    }
    // A property may itself be called `default`, so only the schema keyword counts.
    if (key === "properties" && isObject(value)) {
      return Object.entries(value).flatMap(([name, schema]) =>
        defaultsIn(schema, `${where}/${name}`, seen),
      );
    }
    return key === "default" ? [where] : defaultsIn(value, `${where}/${key}`, seen);
  });
}

type SyncBody =
  LearningPaths["/api/v1/sync/reviews"]["post"]["requestBody"]["content"]["application/json"];

describe("vocabulary contract", () => {
  it("t301_vocabulary_operations_are_in_the_contract", () => {
    const found = OPERATIONS.map(([method, path]) => [
      method,
      path,
      at(operation(method, path), "operationId"),
    ]);

    expect(found).toEqual(OPERATIONS.map(([method, path, id]) => [method, path, id]));
    expect(found).toHaveLength(34);
  });

  it("t301_every_call_with_a_meaning_locks_during_an_exam", () => {
    const locked = OPERATIONS.filter(([, , , lock]) => lock);
    const codes = (method: string, path: string): string[] =>
      Object.keys(
        at(
          resolve(at(operation(method, path), "responses", "409")),
          "content",
          "application/problem+json",
          "examples",
        ) ?? {},
      );

    for (const [method, path, id] of locked) {
      expect(codes(method, path), id).toContain("EXAM_IN_PROGRESS");
    }
    expect(locked).toHaveLength(21);
    expect(operation("post", "/api/v1/sync/reviews")).toBeDefined();
    expect(codes("post", "/api/v1/sync/reviews")).not.toContain("EXAM_IN_PROGRESS");
  });

  it("t301_review_items_tell_a_review_from_an_undo", () => {
    const items = at(requestSchema("post", "/api/v1/sync/reviews"), "properties", "items", "items");
    const [review, undo] = ((at(items, "oneOf") ?? []) as unknown[]).map(resolve);

    expect(at(review, "additionalProperties")).toBe(false);
    expect(at(undo, "additionalProperties")).toBe(false);
    expect(at(review, "required")).toEqual(expect.arrayContaining(["rating", "reviewed_at"]));
    expect(at(undo, "required")).toContain("undo_op_id");
    expect(Object.keys(at(undo, "properties") as JsonObject)).not.toContain("rating");
  });

  it("t301_review_items_carry_the_game_data", () => {
    const schema = (name: string): unknown => at(document, "components", "schemas", name);

    for (const property of ["choices", "synonyms"]) {
      expect(at(schema("ReviewItem"), "required"), property).toContain(property);
      expect(at(schema("ReviewItem"), "properties", property, "items"), property).toEqual(
        at(schema("GameItem"), "properties", property, "items"),
      );
      expect(at(schema("GameItem"), "properties", property, "items"), property).toBeDefined();
    }
  });

  it("t301_import_preview_never_looks_a_meaning_up", () => {
    const meaning = at(
      document,
      "components",
      "schemas",
      "CardImportRow",
      "properties",
      "meaning_vi",
    );

    expect(at(meaning, "description")).toMatch(/never looked up or generated/);
  });

  it("t301_no_request_field_has_a_default", () => {
    const bodies = OPERATIONS.filter(([method, path]) =>
      at(operation(method, path), "requestBody"),
    );

    expect(bodies.length).toBeGreaterThan(8);
    expect(
      bodies.flatMap(([method, path, id]) => defaultsIn(requestSchema(method, path), id)),
    ).toEqual([]);
  });

  it("t327_a_review_item_may_say_what_kind_of_card_it_is", () => {
    const item = at(document, "components", "schemas", "ReviewItem");

    expect(at(item, "required")).not.toContain("kind");
    expect(at(resolve(at(item, "properties", "kind")), "enum")).toEqual(["word", "collocation"]);
  });

  it("t327_a_collocation_session_never_gives_the_phrase_type_away", () => {
    const schema = (name: string): unknown => at(document, "components", "schemas", name);

    expect(at(schema("CollocationSessionItem"), "required")).toEqual(
      expect.arrayContaining(["phrase", "sentence", "choices"]),
    );
    expect(at(schema("CollocationSessionItem"), "properties", "phrase", "type")).toEqual([
      "string",
      "null",
    ]);
    expect(at(resolve(at(schema("CollocationPattern"))), "enum")).toEqual([
      "verb_noun",
      "adj_noun",
      "noun_noun",
      "adv_adj",
      "verb_prep",
      "adj_or_noun_prep",
    ]);
  });

  it("t301_generated_types_accept_the_sync_batch", () => {
    const body: SyncBody = {
      items: [
        {
          op_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0901",
          card_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0902",
          memory: "listen",
          game: "catch_sound",
          rating: "good",
          elapsed_ms: 3100,
          reviewed_at: "2026-12-16T01:10:00Z",
        },
        {
          op_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0903",
          undo_op_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0901",
          reviewed_at: "2026-12-16T01:10:05Z",
        },
      ],
    };

    expectTypeOf(body).toEqualTypeOf<SyncBody>();
    expect(body.items).toHaveLength(2);
  });
});
