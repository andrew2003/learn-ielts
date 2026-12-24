import { readFileSync } from "node:fs";
import { parse } from "yaml";
import { describe, expect, expectTypeOf, it } from "vitest";
import { specFilePath } from "./files.ts";
import type { AiMediaComponents, AppPaths } from "./index.ts";

type JsonObject = Record<string, unknown>;

const document = parse(readFileSync(specFilePath("ai-media"), "utf8")) as JsonObject;

const TASK = "/api/v1/admin/ai/tasks/{task}";
const VERSION = `${TASK}/profiles/{version}`;

/** method, path, operationId. */
const ADMIN_OPERATIONS: readonly [string, string, string][] = [
  ["get", "/api/v1/admin/ai/tasks", "listAiTasks"],
  ["get", `${TASK}/profiles`, "listAiProfiles"],
  ["post", `${TASK}/profiles`, "createAiProfile"],
  ["post", `${VERSION}/advance`, "advanceAiProfile"],
  ["post", `${VERSION}/discard`, "discardAiProfile"],
  ["get", `${VERSION}/impact`, "getAiProfileImpact"],
  ["post", `${TASK}/rollback`, "rollbackAiTask"],
  ["put", `${TASK}/fallback`, "setAiTaskFallback"],
  ["get", "/api/v1/admin/ai/providers", "listAiProviders"],
];

const STEP_UP_OPERATIONS = ["advanceAiProfile", "rollbackAiTask", "setAiTaskFallback"];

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

function operation(method: string, path: string): JsonObject {
  const found = at(document, "paths", path, method);
  if (!isObject(found)) throw new Error(`no operation ${method} ${path}`);
  return found;
}

function parameterNames(method: string, path: string): unknown[] {
  const list = (operation(method, path)["parameters"] ?? []) as unknown[];
  return list.map((entry) => at(resolve(entry), "name"));
}

describe("admin AI contract", () => {
  it("f14_r02_every_admin_ai_operation_is_for_a_signed_in_admin", () => {
    for (const [method, path, id] of ADMIN_OPERATIONS) {
      const found = operation(method, path);

      expect(found["operationId"], path).toBe(id);
      expect(found["security"], id).toEqual([{ cookieAuth: [] }, { bearerAuth: [] }]);
      expect(Object.keys(at(found, "responses") as JsonObject), id).toEqual(
        expect.arrayContaining(["401", "403"]),
      );
    }
    const paths = Object.keys(at(document, "paths") as JsonObject);
    const adminPaths = paths.filter((path) => path.startsWith("/api/v1/admin/"));
    expect(adminPaths.filter((path) => path.startsWith("/api/v1/admin/ai/"))).toHaveLength(8);
    expect(adminPaths).toHaveLength(9);
    expect(adminPaths).toContain("/api/v1/admin/audit/ai-media");
  });

  it("f14_r07_dangerous_ai_calls_need_step_up", () => {
    for (const [method, path, id] of ADMIN_OPERATIONS) {
      const dangerous = STEP_UP_OPERATIONS.includes(id);
      const refusal = resolve(at(operation(method, path), "responses", "403"));
      const examples = at(refusal, "content", "application/problem+json", "examples");

      expect(parameterNames(method, path).includes("X-Step-Up"), id).toBe(dangerous);
      expect(Object.keys(isObject(examples) ? examples : {}).includes("STEP_UP_REQUIRED"), id).toBe(
        dangerous,
      );
    }
  });

  it("f14_r02_every_admin_ai_write_carries_a_key", () => {
    for (const [method, path, id] of ADMIN_OPERATIONS.filter(([method]) => method !== "get")) {
      expect(parameterNames(method, path), id).toEqual(
        expect.arrayContaining(["Idempotency-Key", "X-Requested-With"]),
      );
    }
  });

  it("f14_r02_only_four_characters_of_a_key_are_in_the_contract", () => {
    const provider = at(document, "components", "schemas", "AiProvider");
    const properties = at(provider, "properties") as JsonObject;

    expect(at(provider, "additionalProperties")).toBe(false);
    expect(Object.keys(properties).sort()).toEqual([
      "capabilities",
      "configured",
      "key_last4",
      "provider",
    ]);
    expect(at(properties, "key_last4", "maxLength")).toBe(4);
  });

  it("f14_r03_the_admin_ai_paths_are_in_the_app_client", () => {
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/admin/ai/tasks");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/admin/ai/tasks/{task}/rollback");
    expectTypeOf<AiMediaComponents["schemas"]["AiProfileStage"]>().toEqualTypeOf<
      | "draft"
      | "capability"
      | "calibration"
      | "shadow"
      | "canary"
      | "active"
      | "retired"
      | "discarded"
    >();
  });
});
