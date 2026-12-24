import { readFileSync } from "node:fs";
import { parse } from "yaml";
import { describe, expect, expectTypeOf, it } from "vitest";
import { specFilePath } from "./files.ts";
import type { AppPaths, ContentComponents } from "./index.ts";

type JsonObject = Record<string, unknown>;

const document = parse(readFileSync(specFilePath("content"), "utf8")) as JsonObject;

/** method, path, operationId. */
const STAFF_OPERATIONS: readonly [string, string, string][] = [
  ["get", "/api/v1/admin/content/queue", "listReviewQueue"],
  ["get", "/api/v1/admin/content/queue/{item_id}", "getReviewItem"],
  ["post", "/api/v1/admin/content/queue/{item_id}/claim", "claimReviewItem"],
  ["post", "/api/v1/admin/content/queue/{item_id}/decision", "decideReviewItem"],
  ["post", "/api/v1/admin/content/tests/{test_id}/takedown", "takeDownTest"],
  ["post", "/api/v1/admin/content/tests/{test_id}/restore", "reinstateTest"],
];

function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function at(value: unknown, ...keys: string[]): unknown {
  return keys.reduce<unknown>((node, key) => (isObject(node) ? node[key] : undefined), value);
}

function operation(method: string, path: string): JsonObject {
  const found = at(document, "paths", path, method);
  if (!isObject(found)) throw new Error(`no operation ${method} ${path}`);
  return found;
}

function statuses(method: string, path: string): string[] {
  return Object.keys(at(operation(method, path), "responses") as JsonObject);
}

function schema(name: string): JsonObject {
  return at(document, "components", "schemas", name) as JsonObject;
}

/** Every property name reachable from a schema, following `$ref`s. */
function propertyNames(node: unknown, seen = new Set<string>()): string[] {
  if (Array.isArray(node)) return node.flatMap((item) => propertyNames(item, seen));
  if (!isObject(node)) return [];
  const ref = node["$ref"];
  if (typeof ref === "string") {
    if (seen.has(ref)) return [];
    seen.add(ref);
    return propertyNames(at(document, ...ref.replace(/^#\//, "").split("/")), seen);
  }
  const own = isObject(node["properties"]) ? Object.keys(node["properties"]) : [];
  return [...own, ...Object.values(node).flatMap((value) => propertyNames(value, seen))];
}

describe("content review contract", () => {
  it("f14_r01_every_staff_operation_has_its_id_and_answers_403", () => {
    for (const [method, path, id] of STAFF_OPERATIONS) {
      expect(operation(method, path)["operationId"], path).toBe(id);
      expect(statuses(method, path), path).toEqual(expect.arrayContaining(["401", "403"]));
    }
  });

  it("f14_r01_a_report_can_be_new_or_already_open_and_is_rate_limited", () => {
    const report = operation("post", "/api/v1/content-reports");

    expect(report["operationId"]).toBe("createContentReport");
    expect(statuses("post", "/api/v1/content-reports")).toEqual(
      expect.arrayContaining(["200", "201", "404", "409", "422", "429"]),
    );
    expect(JSON.stringify(report)).toContain("NOT_SHARED");
    expect(schema("ContentReportRequest")["additionalProperties"]).toBe(false);
    expect(schema("ReportReason")["enum"]).toEqual([
      "copyright",
      "wrong_answer",
      "wrong_content",
      "bad_audio",
      "other",
    ]);
  });

  it("f14_r06_no_review_answer_names_a_reporter_or_a_contributor", () => {
    for (const name of ["ReviewQueuePage", "ReviewItemDetail"]) {
      const names = propertyNames(schema(name));

      expect(names.length, name).toBeGreaterThan(5);
      for (const banned of ["reporter_id", "contributor_id", "user_id", "owner_id"]) {
        expect(names, `${name} ${banned}`).not.toContain(banned);
      }
    }
  });

  it("f14_r18_the_documented_refusals_are_named", () => {
    const text = JSON.stringify(at(document, "paths"));

    for (const code of [
      "ALREADY_CLAIMED",
      "ALREADY_DECIDED",
      "NOT_CLAIMED",
      "CONTENT_CHANGED",
      "NOT_AVAILABLE",
      "COPYRIGHT_BLOCKED",
    ]) {
      expect(text, code).toContain(code);
    }
  });

  it("f01_r11_visibility_can_be_changed_on_a_test", () => {
    expectTypeOf<ContentComponents["schemas"]["UpdateTestRequest"]["visibility"]>().toEqualTypeOf<
      "private" | "contribute" | undefined
    >();
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/content-reports");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/admin/content/queue/{item_id}/decision");
  });
});
