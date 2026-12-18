import { readFileSync } from "node:fs";
import { parse } from "yaml";
import { describe, expect, expectTypeOf, it } from "vitest";
import { specFilePath } from "./files.ts";
import type { LearningPaths } from "./index.ts";

type JsonObject = Record<string, unknown>;
type Service = "learning" | "identity";

const documents: Record<Service, JsonObject> = {
  learning: parse(readFileSync(specFilePath("learning"), "utf8")) as JsonObject,
  identity: parse(readFileSync(specFilePath("identity"), "utf8")) as JsonObject,
};

/** service, method, path, operationId. */
const OPERATIONS: readonly [Service, string, string, string][] = [
  ["learning", "get", "/api/v1/grammar/today", "getGrammarToday"],
  ["learning", "get", "/api/v1/grammar/topics", "listGrammarTopics"],
  ["learning", "put", "/api/v1/grammar/order", "setGrammarOrder"],
  ["learning", "get", "/api/v1/grammar/topics/{topic_code}/lesson", "getGrammarLesson"],
  ["learning", "post", "/api/v1/grammar/sessions", "startGrammarSession"],
  ["learning", "get", "/api/v1/grammar/sessions/{session_id}", "getGrammarSession"],
  ["learning", "patch", "/api/v1/grammar/sessions/{session_id}", "updateGrammarSession"],
  ["learning", "post", "/api/v1/grammar/sessions/{session_id}/answers", "answerGrammarExercise"],
  ["learning", "post", "/api/v1/grammar/answers/{answer_id}/dispute", "disputeGrammarFeedback"],
  ["learning", "delete", "/api/v1/grammar/answers/{answer_id}/dispute", "withdrawGrammarDispute"],
  ["learning", "post", "/api/v1/grammar/exercises/{exercise_id}/report", "reportGrammarExercise"],
  ["learning", "get", "/api/v1/grammar/placement", "getGrammarPlacement"],
  ["learning", "post", "/api/v1/grammar/placement", "placeGrammarLevel"],
  ["learning", "get", "/api/v1/grammar/search", "searchGrammar"],
  ["learning", "get", "/api/v1/daily-session", "getDailySession"],
  ["learning", "patch", "/api/v1/daily-session", "updateDailySession"],
  ["learning", "post", "/api/v1/daily-session/items/{item_id}/progress", "saveDailyItemProgress"],
  ["learning", "post", "/api/v1/daily-session/rebuild", "rebuildDailySession"],
  ["learning", "get", "/api/v1/study-plan", "getStudyPlan"],
  ["learning", "put", "/api/v1/study-plan", "saveStudyPlan"],
  ["learning", "post", "/api/v1/guided-sessions", "startGuidedSession"],
  ["learning", "get", "/api/v1/guided-sessions/{session_id}", "getGuidedSession"],
  ["learning", "patch", "/api/v1/guided-sessions/{session_id}", "updateGuidedSession"],
  ["identity", "get", "/api/v1/me/profile", "getProfile"],
  ["identity", "put", "/api/v1/me/profile", "saveProfile"],
  ["identity", "get", "/api/v1/me/settings", "getSettings"],
  ["identity", "patch", "/api/v1/me/settings", "updateSettings"],
  ["identity", "get", "/internal/v1/users/{user_id}/profile", "getUserProfile"],
];

function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function at(value: unknown, ...keys: string[]): unknown {
  return keys.reduce<unknown>((node, key) => (isObject(node) ? node[key] : undefined), value);
}

function resolve(service: Service, value: unknown): unknown {
  const ref = at(value, "$ref");
  return typeof ref === "string"
    ? at(documents[service], ...ref.replace(/^#\//, "").split("/"))
    : value;
}

function operation(service: Service, method: string, path: string): unknown {
  return at(documents[service], "paths", path, method);
}

function operationById(id: string): { service: Service; node: unknown } {
  const found = OPERATIONS.find(([, , , operationId]) => operationId === id);
  if (found === undefined) {
    throw new Error(`unknown operation ${id}`);
  }
  const [service, method, path] = found;
  return { service, node: operation(service, method, path) };
}

function schema(service: Service, name: string): unknown {
  return at(documents[service], "components", "schemas", name);
}

/** Where a schema (or anything it refers to) declares a `default`. */
function defaultsIn(
  service: Service,
  node: unknown,
  where: string,
  seen = new Set<unknown>(),
): string[] {
  const target = resolve(service, node);
  if (Array.isArray(target)) {
    return (target as unknown[]).flatMap((item, index) =>
      defaultsIn(service, item, `${where}/${String(index)}`, seen),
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
      return Object.entries(value).flatMap(([name, child]) =>
        defaultsIn(service, child, `${where}/${name}`, seen),
      );
    }
    return key === "default" ? [where] : defaultsIn(service, value, `${where}/${key}`, seen);
  });
}

type DailyPatch =
  LearningPaths["/api/v1/daily-session"]["patch"]["requestBody"]["content"]["application/json"];
type AnswerBody =
  LearningPaths["/api/v1/grammar/sessions/{session_id}/answers"]["post"]["requestBody"]["content"]["application/json"];

describe("grammar and session contract", () => {
  it("t401_slice_4_operations_are_in_the_contract", () => {
    const found = OPERATIONS.map(([service, method, path]) => [
      service,
      method,
      path,
      at(operation(service, method, path), "operationId"),
    ]);

    expect(found).toEqual(OPERATIONS);
    expect(found).toHaveLength(28);
  });

  it("t401_every_call_declares_the_common_errors", () => {
    const missing = OPERATIONS.flatMap(([service, method, path, id]) => {
      const node = operation(service, method, path);
      const wanted = ["400", "401", "429", "500", "503", ...(path.includes("{") ? ["404"] : [])];
      return wanted
        .filter((status) => at(node, "responses", status) === undefined)
        .map((status) => `${id} ${status}`);
    });

    expect(missing).toEqual([]);
  });

  it("t401_an_unanswered_exercise_carries_no_answer", () => {
    const exercise = schema("learning", "GrammarExercise");
    const properties = Object.keys(at(exercise, "properties") ?? {});

    expect(at(exercise, "additionalProperties")).toBe(false);
    expect(properties).toContain("exercise_id");
    for (const secret of ["accepted", "distractors", "explanation", "error_code", "correct"]) {
      expect(properties, secret).not.toContain(secret);
    }
  });

  it("t401_guided_session_calls_lock_during_an_exam", () => {
    for (const id of ["startGuidedSession", "getGuidedSession", "updateGuidedSession"]) {
      const { service, node } = operationById(id);
      const examples = at(
        resolve(service, at(node, "responses", "409")),
        "content",
        "application/problem+json",
        "examples",
      );

      expect(Object.keys((examples ?? {}) as JsonObject), id).toContain("EXAM_IN_PROGRESS");
    }
  });

  it("t401_stale_plan_edits_are_refused", () => {
    for (const id of ["updateDailySession", "updateGuidedSession"]) {
      const { service, node } = operationById(id);
      const parameters = ((at(node, "parameters") ?? []) as unknown[]).map((entry) =>
        resolve(service, entry),
      );
      const ifMatch = parameters.find((parameter) => at(parameter, "name") === "If-Match");

      expect(at(ifMatch, "required"), id).toBe(true);
      expect(at(node, "responses", "412"), id).toBeDefined();
    }
  });

  it("t401_every_session_answer_carries_its_etag", () => {
    const versioned = ["DailySession", "GuidedSession"].map(
      (name) => `#/components/schemas/${name}`,
    );
    const answers = OPERATIONS.flatMap(([service, method, path, id]) =>
      ["200", "201"].map((status) => {
        const answer = resolve(service, at(operation(service, method, path), "responses", status));
        const ref = at(answer, "content", "application/json", "schema", "$ref");
        return { name: `${id} ${status}`, ref, answer };
      }),
    ).filter(({ ref }) => typeof ref === "string" && versioned.includes(ref));

    expect(answers.length).toBeGreaterThan(0);
    expect(
      answers
        .filter(({ answer }) => at(answer, "headers", "ETag") === undefined)
        .map(({ name }) => name),
    ).toEqual([]);
  });

  it("t401_every_profile_answer_can_be_skipped", () => {
    for (const name of ["ProfileInput", "SettingsInput"]) {
      expect(schema("identity", name), name).toBeDefined();
      expect(at(schema("identity", name), "required"), name).toBeUndefined();
    }
  });

  it("t401_no_request_field_has_a_default", () => {
    const bodies = OPERATIONS.filter(([service, method, path]) =>
      at(operation(service, method, path), "requestBody"),
    );

    expect(bodies).toHaveLength(14);
    expect(
      bodies.flatMap(([service, method, path, id]) =>
        defaultsIn(
          service,
          at(
            operation(service, method, path),
            "requestBody",
            "content",
            "application/json",
            "schema",
          ),
          id,
        ),
      ),
    ).toEqual([]);
  });

  it("t401_generated_types_accept_the_daily_ops", () => {
    const item = "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0f01";
    const patch: DailyPatch = {
      ops: [
        { op: "remove", item_id: item },
        { op: "defer", item_id: item },
        { op: "replace", item_id: item, kind: "grammar_review" },
        { op: "add", kind: "vocab_review" },
        { op: "move", item_id: item, to_index: 0 },
      ],
    };
    const answer: AnswerBody = { op_id: item, exercise_id: item, value: ["She", "goes"] };

    expectTypeOf(patch).toEqualTypeOf<DailyPatch>();
    expect(patch.ops).toHaveLength(5);
    expect(answer.value).toHaveLength(2);
  });

  it("t419_the_contract_has_the_game_modes", () => {
    const modes = at(documents.learning, "components", "schemas", "GrammarSessionMode", "enum");
    const start = at(operation("learning", "post", "/api/v1/grammar/sessions"), "description");
    const update = at(
      operation("learning", "patch", "/api/v1/grammar/sessions/{session_id}"),
      "description",
    );

    expect(modes).toEqual(["lesson", "review", "game_fix_error", "game_reorder"]);
    expect(start).toContain("NOT_ENOUGH_EXERCISES");
    expect(update).toContain("422");
  });
});
