import { readFileSync } from "node:fs";
import { parse } from "yaml";
import { describe, expect, expectTypeOf, it } from "vitest";
import { generatedFilePath, specFilePath } from "./files.ts";
import { describeDrift, generateTypes } from "./generate.ts";
import { checkHouseRules, type Contract } from "./house-rules.ts";
import {
  createGatewayClient,
  type AiMediaComponents,
  type AppPaths,
  type ContentComponents,
  type LearningComponents,
  type PracticeComponents,
} from "./index.ts";
import { API_SERVICES, type ApiService } from "./services.ts";

function readSpec(service: ApiService): string {
  return readFileSync(specFilePath(service), "utf8");
}

function readContracts(): Contract[] {
  return API_SERVICES.map((service) => ({
    file: `${service}.yaml`,
    document: parse(readSpec(service)) as unknown,
  }));
}

function contractFrom(file: string, yaml: string): Contract {
  return { file, document: parse(yaml) as unknown };
}

describe("generated client", () => {
  it.each(API_SERVICES)("t1_09_generated_client_matches_contract: %s", async (service) => {
    const fresh = await generateTypes(readSpec(service));
    const committed = readFileSync(generatedFilePath(service), "utf8");

    expect(describeDrift(service, committed, fresh)).toBeNull();
  });

  it("t1_09_stale_client_is_reported_with_the_file_and_the_command", async () => {
    const committed = readFileSync(generatedFilePath("identity"), "utf8");
    const edited = readSpec("identity").replace(
      "Liveness check; answers without a database or broker.",
      "Liveness check, reworded.",
    );
    expect(edited).not.toBe(readSpec("identity"));

    const message = describeDrift("identity", committed, await generateTypes(edited));

    expect(message).toContain("identity.ts");
    expect(message).toContain("pnpm api:generate");
  });

  it("t1_09_renamed_field_changes_the_output", async () => {
    const edited = readSpec("content").replaceAll("trace_id", "request_id");

    const fresh = await generateTypes(edited);

    expect(fresh).not.toBe(readFileSync(generatedFilePath("content"), "utf8"));
    expect(fresh).toContain("request_id");
  });

  it.each(API_SERVICES)(
    "every file is valid and starts with the do-not-edit header: %s",
    async (service) => {
      const types = await generateTypes(readSpec(service));

      expect(types).toContain("Do not edit by hand");
      expect(types).toContain('"/health"');
    },
  );
});

describe("contract files", () => {
  it("t1_09_problem_schema_identical_in_all_files", () => {
    const schemas = readContracts().map(
      ({ document }) =>
        (document as { components: { schemas: { Problem: unknown } } }).components.schemas.Problem,
    );

    expect(schemas).toHaveLength(6);
    for (const schema of schemas) {
      expect(schema).toEqual(schemas[0]);
    }
  });

  it("problem schema has the fields of the error shape", () => {
    const first = readContracts()[0]?.document as {
      components: {
        schemas: { Problem: { required: string[]; properties: Record<string, unknown> } };
      };
    };
    const problem = first.components.schemas.Problem;

    expect(Object.keys(problem.properties).sort()).toEqual(
      ["code", "detail", "errors", "status", "title", "trace_id", "type"].sort(),
    );
    expect(problem.required).toEqual(expect.arrayContaining(["type", "title", "status", "code"]));
  });

  it("every file has the idempotency key parameter and a plain health check", () => {
    for (const { file, document } of readContracts()) {
      const doc = document as {
        info: { version: string };
        paths: Record<string, unknown>;
        components: {
          parameters: { IdempotencyKey: { in: string; required: boolean; name: string } };
        };
      };
      expect(doc.info.version, file).toBe("0.1.0");
      expect(Object.keys(doc.paths), file).toContain("/health");
      if (
        ![
          "identity.yaml",
          "gateway.yaml",
          "content.yaml",
          "ai-media.yaml",
          "practice.yaml",
          "learning.yaml",
        ].includes(file)
      ) {
        expect(Object.keys(doc.paths), file).toEqual(["/health"]);
      }
      expect(doc.components.parameters.IdempotencyKey, file).toMatchObject({
        name: "Idempotency-Key",
        in: "header",
        required: true,
      });
    }
  });

  it("t1_09_house_rules_pass_for_the_real_files", () => {
    expect(checkHouseRules(readContracts())).toEqual([]);
  });
});

const PROBLEM_RESPONSE = `
        "404":
          description: Not found.
          content:
            application/problem+json:
              schema:
                type: object
`;

function spec(path: string, operation: string): string {
  return `openapi: 3.1.0
info:
  title: Test
  version: 0.1.0
paths:
  ${path}:
${operation}
components:
  parameters:
    IdempotencyKey:
      name: Idempotency-Key
      in: header
      required: true
      schema:
        type: string
`;
}

const GOOD_GET = `    get:
      operationId: getThing
      parameters:
        - name: thing_id
          in: path
          required: true
          schema:
            type: string
            format: uuid
      responses:
        "200":
          description: ok
${PROBLEM_RESPONSE}`;

describe("house rules", () => {
  it("t1_09_house_rules_accept_a_good_spec", () => {
    const contract = contractFrom("good.yaml", spec("/api/v1/things/{thing_id}", GOOD_GET));

    expect(checkHouseRules([contract])).toEqual([]);
  });

  it("t1_09_house_rules_reject_bad_specs", () => {
    const cases: { rule: string; contract: Contract }[] = [
      {
        rule: "path-prefix",
        contract: contractFrom("a.yaml", spec("/things", GOOD_GET.replace("thing_id", "x"))),
      },
      {
        rule: "idempotency-key",
        contract: contractFrom(
          "b.yaml",
          spec(
            "/api/v1/things",
            `    post:
      operationId: createThing
      responses:
        "201":
          description: created
`,
          ),
        ),
      },
      {
        rule: "problem-json",
        contract: contractFrom(
          "c.yaml",
          spec(
            "/api/v1/things",
            `    get:
      operationId: listThings
      responses:
        "500":
          description: broken
          content:
            application/json:
              schema:
                type: object
`,
          ),
        ),
      },
      {
        rule: "uuid-path-parameter",
        contract: contractFrom(
          "d.yaml",
          spec("/api/v1/things/{thing_id}", GOOD_GET.replace("            format: uuid\n", "")),
        ),
      },
      {
        rule: "operation-id",
        contract: contractFrom(
          "e.yaml",
          spec("/api/v1/things/{thing_id}", GOOD_GET.replace("getThing", "get_thing")),
        ),
      },
    ];

    for (const { rule, contract } of cases) {
      const found = checkHouseRules([contract]).map((violation) => violation.rule);
      expect(found, rule).toContain(rule);
    }
  });

  it("t1_09_house_rules_reject_duplicate_operation_ids_across_files", () => {
    const first = contractFrom("one.yaml", spec("/api/v1/things/{thing_id}", GOOD_GET));
    const second = contractFrom("two.yaml", spec("/api/v1/other/{thing_id}", GOOD_GET));

    const found = checkHouseRules([first, second]);

    expect(found.map((violation) => [violation.file, violation.rule])).toEqual([
      ["two.yaml", "operation-id"],
    ]);
  });

  it("writes under /internal/v1 also need the idempotency key", () => {
    const write = `    put:
      operationId: replaceThing
      responses:
        "204":
          description: done
`;

    const found = checkHouseRules([contractFrom("f.yaml", spec("/internal/v1/things", write))]);

    expect(found.map((violation) => violation.rule)).toEqual(["idempotency-key"]);
  });

  it("a write that references the key passes, and a referenced problem response is followed", () => {
    const write = `    post:
      operationId: createThing
      parameters:
        - $ref: "#/components/parameters/IdempotencyKey"
      responses:
        "201":
          description: created
        "409":
          $ref: "#/components/responses/Conflict"
`;
    const withResponses = `${spec("/api/v1/things", write)}  responses:
    Conflict:
      description: conflict
      content:
        application/problem+json:
          schema:
            type: object
`;

    expect(checkHouseRules([contractFrom("g.yaml", withResponses)])).toEqual([]);
  });
});

type Doc = {
  paths: Record<string, Record<string, Record<string, unknown>>>;
  components: { schemas: Record<string, { properties?: Record<string, unknown> }> };
};

function docOf(service: ApiService): Doc {
  return parse(readSpec(service)) as Doc;
}

const WRITES = ["post", "put", "patch", "delete"];

function operations(
  doc: Doc,
): { label: string; path: string; method: string; op: Record<string, unknown> }[] {
  return Object.entries(doc.paths).flatMap(([path, item]) =>
    Object.entries(item)
      .filter(([method]) => ["get", ...WRITES].includes(method))
      .map(([method, op]) => ({ label: `${method.toUpperCase()} ${path}`, path, method, op })),
  );
}

describe("slice 1 contract", () => {
  it("t1_12_identity_l1_paths_exact", () => {
    const found = operations(docOf("identity"))
      .map((o) => o.label)
      .sort();

    expect(found).toEqual(
      [
        "GET /health",
        "POST /api/v1/auth/otp",
        "POST /api/v1/auth/otp/verify",
        "POST /api/v1/auth/refresh",
        "POST /api/v1/auth/logout",
        "GET /api/v1/me",
        "PATCH /api/v1/me",
        "GET /api/v1/me/devices",
        "DELETE /api/v1/me/devices/{device_id}",
        "GET /api/v1/me/profile",
        "PUT /api/v1/me/profile",
        "GET /api/v1/me/settings",
        "PATCH /api/v1/me/settings",
        "GET /internal/v1/users/{user_id}/profile",
        "GET /internal/v1/jwks",
        "GET /internal/v1/sessions/revoked",
        "GET /api/v1/auth/2fa",
        "POST /api/v1/auth/2fa/setup",
        "POST /api/v1/auth/2fa/verify",
        "POST /api/v1/auth/2fa/recovery",
        "POST /api/v1/auth/step-up",
        "GET /api/v1/admin/users",
        "GET /api/v1/admin/users/{user_id}",
        "POST /api/v1/admin/users/{user_id}/lock",
        "POST /api/v1/admin/users/{user_id}/unlock",
        "PUT /api/v1/admin/users/{user_id}/roles",
        "PUT /api/v1/admin/users/{user_id}/groups",
        "GET /api/v1/admin/groups",
        "POST /api/v1/admin/groups",
        "PATCH /api/v1/admin/groups/{group_id}",
        "DELETE /api/v1/admin/groups/{group_id}",
        "GET /internal/v1/users/{user_id}/limits",
        "GET /api/v1/admin/audit/identity",
      ].sort(),
    );
  });

  it("t1_12_gateway_own_paths_exact", () => {
    expect(Object.keys(docOf("gateway").paths).sort()).toEqual(
      ["/api/v1/events", "/api/v1/meta", "/health", "/ready"].sort(),
    );
  });

  it("t1_12_every_write_has_idempotency_key_and_csrf_header", () => {
    for (const service of ["identity", "gateway"] as const) {
      for (const { label, path, method, op } of operations(docOf(service))) {
        if (!WRITES.includes(method)) continue;
        const refs = JSON.stringify(op["parameters"] ?? []);
        expect(refs, `${service} ${label}`).toContain("#/components/parameters/IdempotencyKey");
        if (!path.startsWith("/internal/")) {
          expect(refs, `${service} ${label}`).toContain("#/components/parameters/WebRequest");
        }
      }
    }
  });

  it("t1_12_documented_error_codes_present", () => {
    const identity = readSpec("identity");
    const gateway = readSpec("gateway");
    for (const code of [
      "OTP_RATE_LIMITED",
      "OTP_INVALID",
      "OTP_EXPIRED",
      "OTP_LOCKED",
      "REFRESH_REUSED",
      "PRECONDITION_FAILED",
    ]) {
      expect(identity, code).toContain(code);
    }
    for (const code of ["NOT_READY", "APP_TOO_OLD", "ADMIN_LOCKED_STARTUP"]) {
      expect(gateway, code).toContain(code);
    }
  });

  it("t1_12_no_secret_in_session_schema", () => {
    const schemas = docOf("identity").components.schemas;
    for (const name of ["Session", "Me", "Device"]) {
      for (const property of Object.keys(schemas[name]?.properties ?? {})) {
        expect(property, name).not.toMatch(/token|password|^code$/i);
      }
    }
    expect(readSpec("identity")).not.toMatch(/access_token|refresh_token/);
  });

  it("t1_12_otp_request_and_verify_have_no_auth", () => {
    const publicIds = ["requestOtp", "verifyOtp"];
    for (const { label, path, op } of operations(docOf("identity"))) {
      if (path === "/health") continue;
      const id = op["operationId"] as string;
      const security = op["security"] as Record<string, unknown>[] | undefined;
      if (publicIds.includes(id)) {
        expect(security, label).toEqual([]);
      } else if (path.startsWith("/internal/")) {
        expect(security, label).toEqual([{ serviceToken: [] }]);
      } else if (id === "refreshSession") {
        expect(security, label).toEqual([{ refreshCookie: [] }]);
      } else {
        expect(security?.length ?? 0, label).toBeGreaterThan(0);
      }
    }
  });

  it("t1_12_device_path_param_is_uuid", () => {
    const op = docOf("identity").paths["/api/v1/me/devices/{device_id}"]?.["delete"] as {
      operationId: string;
      parameters: { name: string; in: string; schema: { format: string } }[];
    };
    const parameter = op.parameters.find((p) => p.in === "path");

    expect(op.operationId).toBe("revokeMyDevice");
    expect(parameter?.name).toBe("device_id");
    expect(parameter?.schema.format).toBe("uuid");
  });

  it("t1_12_ready_exempt_from_prefix_rule", () => {
    const get = (path: string) => spec(path, GOOD_GET.replace("thing_id", "x"));
    const rules = (path: string) =>
      checkHouseRules([contractFrom("r.yaml", get(path))]).map((v) => v.rule);

    expect(rules("/ready")).toEqual([]);
    expect(rules("/readyz")).toContain("path-prefix");
    expect(rules("/status")).toContain("path-prefix");
  });

  it("t1_12_app_client_types", () => {
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/auth/otp");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/me");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/meta");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/events");
    expectTypeOf<keyof AppPaths>().not.toEqualTypeOf<never>();
    expectTypeOf<ContentComponents["schemas"]["ImportState"]>().toHaveProperty("steps");
    expectTypeOf<"/internal/v1/jwks">().not.toExtend<keyof AppPaths>();

    const client = createGatewayClient("http://localhost:8080");
    expect(typeof client.GET).toBe("function");
  });
});

describe("t1_21_create_gateway_client_accepts_fetch", () => {
  it("uses the given fetch and still works with one argument", async () => {
    const seen: string[] = [];
    const fake = (input: Request): Promise<Response> => {
      seen.push(input.url);
      return Promise.resolve(Response.json({ ok: true }));
    };
    const client = createGatewayClient("http://gateway.test", { fetch: fake as typeof fetch });
    await client.GET("/api/v1/meta");
    expect(seen).toEqual(["http://gateway.test/api/v1/meta"]);

    expect(typeof createGatewayClient("http://gateway.test").GET).toBe("function");
  });
});

const CONTENT_L1 = [
  "GET /health",
  "GET /api/v1/admin/audit/content",
  "POST /api/v1/uploads",
  "GET /api/v1/uploads/{upload_id}",
  "POST /api/v1/uploads/{upload_id}/complete",
  "DELETE /api/v1/uploads/{upload_id}",
  "POST /api/v1/imports",
  "GET /api/v1/imports",
  "GET /api/v1/imports/{import_id}",
  "GET /api/v1/imports/{import_id}/detected-tests",
  "POST /api/v1/imports/{import_id}/select-tests",
  "GET /api/v1/imports/{import_id}/audio-map",
  "PUT /api/v1/imports/{import_id}/audio-map",
  "PUT /api/v1/imports/{import_id}/files/{slot}",
  "PATCH /api/v1/imports/{import_id}/originals",
  "GET /api/v1/imports/{import_id}/pages/{n}",
  "GET /api/v1/imports/{import_id}/sections/{skill}",
  "PATCH /api/v1/imports/{import_id}/sections/{skill}",
  "POST /api/v1/imports/{import_id}/sections/{skill}/undo",
  "POST /api/v1/imports/{import_id}/retry",
  "POST /api/v1/imports/{import_id}/complete",
  "DELETE /api/v1/imports/{import_id}",
  "GET /api/v1/test-sets",
  "GET /api/v1/test-sets/{test_set_id}",
  "GET /api/v1/tests",
  "GET /api/v1/tests/{test_id}",
  "POST /api/v1/media/links",
  "POST /internal/v1/snapshots",
  "GET /internal/v1/versions/{version_id}/answers",
  "GET /internal/v1/sections/{section_id}/transcript",
  "GET /internal/v1/imports/{import_id}/material",
  "PUT /api/v1/questions/{question_id}/answer-override",
  "DELETE /api/v1/questions/{question_id}/answer-override",
  "GET /api/v1/questions/{question_id}/answer-history",
  "GET /api/v1/sections/{section_id}/transcript",
  "PATCH /api/v1/sections/{section_id}/transcript",
  "PATCH /api/v1/tests/{test_id}",
  "DELETE /api/v1/tests/{test_id}",
  "GET /api/v1/trash/tests",
  "POST /api/v1/trash/tests/{test_id}/restore",
  "GET /internal/v1/versions/{version_id}/material",
  "POST /internal/v1/ai-sections",
  "GET /internal/v1/sections/candidates",
  "GET /internal/v1/transcripts/search",
  "GET /internal/v1/listening/parts",
  "GET /internal/v1/sections/{section_id}/keyword-source",
  "POST /api/v1/content-reports",
  "GET /api/v1/admin/content/queue",
  "GET /api/v1/admin/content/queue/{item_id}",
  "POST /api/v1/admin/content/queue/{item_id}/claim",
  "POST /api/v1/admin/content/queue/{item_id}/decision",
  "POST /api/v1/admin/content/tests/{test_id}/takedown",
  "POST /api/v1/admin/content/tests/{test_id}/restore",
];

const CONTENT_ERROR_CODES = [
  "DUPLICATE_IMPORT",
  "TYPE_MISMATCH",
  "FILE_TOO_LARGE",
  "PART_DUPLICATED",
  "STEP_NOT_FAILED",
  "WARNINGS_NOT_CONFIRMED",
  "COPYRIGHT_BLOCKED",
  "PRECONDITION_FAILED",
  "NOT_READY",
  "IN_USE",
  "FILE_CORRUPT",
  "FILE_INFECTED",
  "WITHDRAWN",
  "MARK_OUT_OF_RANGE",
  "MARK_ORDER",
  "PARTS_MISSING",
  "NOT_AVAILABLE",
  "NOTHING_TO_UNDO",
  "UNSUPPORTED_FILE_TYPE",
  "NO_USABLE_FILE",
  "NOT_READY",
];

type Json = Record<string, unknown>;
type ContentDoc = Doc & { components: Doc["components"] & Record<string, Json> };

function contentDoc(): ContentDoc {
  return docOf("content");
}

function contentOp(id: string): Json {
  const found = operations(contentDoc()).find((o) => o.op["operationId"] === id);
  if (found === undefined) throw new Error(`no operation ${id}`);
  return found.op;
}

function asJson(value: unknown): Json {
  return (value ?? {}) as Json;
}

/** Paths of every open object (no listed properties, or extra keys allowed) under a schema. */
function openObjects(doc: ContentDoc, schema: unknown): string[] {
  const open: string[] = [];
  const seen = new Set<string>();
  const walk = (node: unknown, path: string): void => {
    if (Array.isArray(node)) {
      node.forEach((item, index) => {
        walk(item, `${path}/${String(index)}`);
      });
      return;
    }
    if (typeof node !== "object" || node === null) return;
    const object = node as Json;
    const ref = object["$ref"];
    if (typeof ref === "string") {
      if (seen.has(ref)) return;
      seen.add(ref);
      let target: unknown = doc;
      for (const part of ref.replace(/^#\//, "").split("/")) target = asJson(target)[part];
      walk(target, ref);
      return;
    }
    if (
      object["type"] === "object" &&
      (object["properties"] === undefined || object["additionalProperties"] === true)
    ) {
      open.push(path);
    }
    for (const [key, value] of Object.entries(object)) {
      if (key === "properties") {
        for (const [name, child] of Object.entries(asJson(value))) walk(child, `${path}/${name}`);
      } else if (key === "items" || key === "allOf" || key === "oneOf" || key === "anyOf") {
        walk(value, `${path}/${key}`);
      }
    }
  };
  walk(schema, "");
  return open;
}

/** Every property name reachable from a schema, following `$ref`s at any depth. */
function propertyNames(doc: ContentDoc, schema: unknown, seen = new Set<string>()): string[] {
  const names: string[] = [];
  const walk = (node: unknown): void => {
    if (Array.isArray(node)) {
      node.forEach(walk);
      return;
    }
    if (typeof node !== "object" || node === null) return;
    const object = node as Json;
    const ref = object["$ref"];
    if (typeof ref === "string") {
      if (seen.has(ref)) return;
      seen.add(ref);
      let target: unknown = doc;
      for (const part of ref.replace(/^#\//, "").split("/")) target = asJson(target)[part];
      walk(target);
      return;
    }
    for (const [key, value] of Object.entries(object)) {
      if (key === "properties") {
        names.push(...Object.keys(asJson(value)));
        for (const [name, child] of Object.entries(asJson(value))) {
          // word_limit is the question's own limit {words, numbers}, not recognised words.
          if (name !== "word_limit") walk(child);
        }
      } else if (key !== "example" && key !== "examples") {
        walk(value);
      }
    }
  };
  walk(schema);
  return names;
}

function exampleNamesAndCodes(op: Json): string {
  return JSON.stringify(op["responses"]);
}

describe("t1_23 content contract", () => {
  it("t1_23_content_l1_paths_exact", () => {
    const found = operations(contentDoc())
      .map((o) => o.label)
      .sort();

    expect(found).toEqual([...CONTENT_L1].sort());
    const text = readSpec("content");
    for (const left of ["/taxonomy", "/composites"]) {
      expect(text, left).not.toContain(left);
    }
  });

  it("t1_23_every_operation_has_example_and_error_codes", () => {
    const doc = contentDoc();
    for (const { label, path, op } of operations(doc)) {
      if (path === "/health") continue;
      const body = asJson(asJson(asJson(op["requestBody"])["content"])["application/json"]);
      if (op["requestBody"] !== undefined) {
        expect("example" in body || "examples" in body, `${label} request example`).toBe(true);
      }
      for (const [status, response] of Object.entries(asJson(op["responses"]))) {
        if (!status.startsWith("2")) continue;
        const json = asJson(asJson(asJson(response)["content"])["application/json"]);
        if (Object.keys(json).length > 0) {
          expect("example" in json || "examples" in json, `${label} ${status} example`).toBe(true);
        }
      }
      const problems = Object.entries(asJson(op["responses"])).filter(([status]) =>
        /^[45]/.test(status),
      );
      expect(problems.length, label).toBeGreaterThan(0);
    }
    const all = JSON.stringify(doc.paths);
    for (const code of CONTENT_ERROR_CODES) {
      expect(all, code).toContain(`"code":"${code}"`);
    }
    expect(all).toContain('"existing_import_id"');
  });

  it("t1_23_every_write_has_key_and_csrf_header_internal_only_key", () => {
    for (const { label, path, method, op } of operations(contentDoc())) {
      if (!WRITES.includes(method)) continue;
      const refs = JSON.stringify(op["parameters"] ?? []);
      expect(refs, label).toContain("#/components/parameters/IdempotencyKey");
      if (path.startsWith("/internal/")) {
        expect(refs, label).not.toContain("WebRequest");
      } else {
        expect(refs, label).toContain("#/components/parameters/WebRequest");
      }
    }
    expect(JSON.stringify(contentOp("createSnapshot")["parameters"])).not.toContain("WebRequest");
  });

  it("t1_23_security_per_group", () => {
    for (const { label, path, op } of operations(contentDoc())) {
      if (path === "/health") continue;
      const security = op["security"] as Json[] | undefined;
      if (path.startsWith("/internal/")) {
        expect(security, label).toEqual([{ serviceToken: [] }]);
      } else {
        expect(security, label).toEqual([{ cookieAuth: [] }, { bearerAuth: [] }]);
      }
    }
  });

  it("t1_23_edit_section_requires_if_match", () => {
    const edit = contentOp("editImportSection");
    const header = (edit["parameters"] as Json[]).find((p) => p["name"] === "If-Match");
    expect(header).toMatchObject({ in: "header", required: true });
    expect(Object.keys(asJson(edit["responses"]))).toContain("412");
    const get = asJson(asJson(contentOp("getImportSection")["responses"])["200"]);
    expect(Object.keys(asJson(get["headers"]))).toContain("ETag");
  });

  it("t1_23_audio_times_are_integer_ms", () => {
    const doc = contentDoc();
    const found: string[] = [];
    const walk = (node: unknown): void => {
      if (Array.isArray(node)) {
        node.forEach(walk);
        return;
      }
      if (typeof node !== "object" || node === null) return;
      for (const [key, value] of Object.entries(node as Json)) {
        if (key === "properties") {
          for (const [name, spec] of Object.entries(asJson(value))) {
            if (name.endsWith("_ms")) {
              expect(spec, name).toMatchObject({ type: "integer", format: "int32" });
              expect(asJson(spec)["minimum"] as number, name).toBeGreaterThanOrEqual(0);
              found.push(name);
            }
          }
        }
        if (key !== "example" && key !== "examples") walk(value);
      }
    };
    walk(doc);
    for (const name of ["start_ms", "end_ms", "at_ms", "duration_ms", "source_start_ms"]) {
      expect(found, name).toContain(name);
    }
    const evidence = asJson(asJson(doc.components["schemas"])["PreviewQuestion"]);
    const example = asJson(asJson(evidence["example"])["evidence"]);
    expect(Number.isInteger(example["start_ms"])).toBe(true);
    expect(Number.isInteger(example["end_ms"])).toBe(true);
    const op = asJson(asJson(asJson(doc.components["schemas"])["Op"])["examples"]);
    expect(JSON.stringify(op)).not.toMatch(/_ms":\s*\d+\.\d/);
  });

  it("t1_23_playback_plan_fixes_the_timeline", () => {
    const schemas = asJson(contentDoc().components["schemas"]);
    const plan = asJson(schemas["PlaybackPlan"]);
    expect(plan["required"]).toEqual(
      expect.arrayContaining(["source_duration_ms", "play_duration_ms", "segments"]),
    );
    const segment = asJson(asJson(asJson(plan["properties"])["segments"])["items"]);
    expect(segment["required"]).toEqual(
      expect.arrayContaining(["kind", "play_start_ms", "duration_ms"]),
    );
    expect(asJson(asJson(segment["properties"])["kind"])["enum"]).toEqual(["audio", "silence"]);
    expect(String(plan["description"])).toMatch(/source/);
    expect(String(plan["description"])).toMatch(/play/);
  });

  it("t1_23_snapshot_has_no_answers", () => {
    const doc = contentDoc();
    const names = propertyNames(doc, { $ref: "#/components/schemas/Snapshot" });

    expect(names.length).toBeGreaterThan(5);
    for (const banned of [
      "accepted",
      "accepted_set",
      "answers",
      "answer_key",
      "evidence",
      "transcript",
      "words",
    ]) {
      expect(names, banned).not.toContain(banned);
    }
    expect(openObjects(doc, { $ref: "#/components/schemas/Snapshot" })).toEqual([]);
  });

  it("t1_23_create_import_answers_404_for_a_foreign_file", () => {
    const op = contentOp("createImport");
    expect(asJson(op["responses"])["404"]).toBeDefined();
    expect(String(op["description"])).toMatch(/file_id/);
    expect(String(op["description"])).toMatch(/404, never 403/);
  });

  it("t1_23_house_rule_ms_integer_rejects_bad_specs", () => {
    const withSchema = (schema: string, extra = "") =>
      contractFrom(
        "m.yaml",
        `openapi: 3.1.0
info:
  title: Test
  version: 0.1.0
paths: {}
components:
  schemas:
${schema}${extra}`,
      );
    const bad = [
      withSchema(
        "    Mark:\n      type: object\n      properties:\n        start_ms:\n          type: number\n          minimum: 0\n",
      ),
      withSchema(
        "    Mark:\n      type: object\n      properties:\n        start_ms:\n          type: string\n",
      ),
      withSchema(
        "    Mark:\n      type: object\n      properties:\n        start_ms:\n          type: integer\n",
      ),
      withSchema(
        "    List:\n      type: array\n      items:\n        type: object\n        properties:\n          end_ms:\n            type: integer\n            minimum: -1\n",
      ),
      withSchema(
        '    Mark:\n      type: object\n      properties:\n        at_ms:\n          $ref: "#/components/schemas/Loose"\n',
        "    Loose:\n      type: number\n",
      ),
    ];
    for (const contract of bad) {
      const found = checkHouseRules([contract]).filter((v) => v.rule === "ms-integer");
      expect(found.length).toBe(1);
      expect(found[0]?.file).toBe("m.yaml");
      expect(found[0]?.message).toMatch(/_ms|start_ms|end_ms|at_ms/);
    }
    const good = withSchema(
      '    Mark:\n      type: object\n      properties:\n        start_ms:\n          $ref: "#/components/schemas/Ms"\n',
      "    Ms:\n      type: integer\n      format: int32\n      minimum: 0\n",
    );
    expect(checkHouseRules([good])).toEqual([]);
  });

  it("t1_23_house_rules_pass_for_all_six_files", () => {
    const contracts = readContracts();
    expect(contracts).toHaveLength(6);
    expect(checkHouseRules(contracts)).toEqual([]);
  });

  it("t1_23_enums_are_complete_and_path_params_typed", () => {
    const doc = contentDoc();
    const parameters = new Map<string, Json>();
    for (const { op, path } of operations(doc)) {
      for (const parameter of (op["parameters"] ?? []) as Json[]) {
        if (parameter["in"] === "path")
          parameters.set(`${path}:${String(parameter["name"])}`, parameter);
      }
    }
    for (const [key, parameter] of parameters) {
      const schema = asJson(parameter["schema"]);
      if (key.endsWith("_id")) expect(schema["format"], key).toBe("uuid");
      if (key.endsWith(":n")) expect(schema, key).toMatchObject({ type: "integer", minimum: 1 });
      if (key.endsWith(":skill")) {
        expect(schema["enum"], key).toEqual(["listening", "reading", "writing", "speaking"]);
      }
    }
    expect(parameters.size).toBeGreaterThan(10);
    const state = asJson(
      asJson(asJson(asJson(doc.components["schemas"])["ImportState"])["properties"])["state"],
    );
    expect(state["enum"]).toEqual([
      "uploaded",
      "checked",
      "paged",
      "tests_detected",
      "tests_selected",
      "recognized",
      "transcribed",
      "aligned",
      "preview",
      "completed",
      "failed",
      "rejected",
    ]);
    expect(exampleNamesAndCodes(contentOp("createImport"))).toContain("NOT_AVAILABLE");
  });

  it("t1_23_app_client_has_content_calls_and_no_internal", () => {
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/imports");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/tests/{test_id}");
    expectTypeOf<"/internal/v1/snapshots">().not.toExtend<keyof AppPaths>();
    expectTypeOf<"/internal/v1/versions/{version_id}/answers">().not.toExtend<keyof AppPaths>();
  });
});

const PRACTICE_L1 = [
  "GET /health",
  "POST /api/v1/attempts",
  "GET /api/v1/attempts/{attempt_id}",
  "GET /api/v1/attempts/{attempt_id}/content",
  "POST /api/v1/attempts/{attempt_id}/events",
  "POST /api/v1/attempts/{attempt_id}/heartbeat",
  "POST /api/v1/attempts/{attempt_id}/leave",
  "POST /api/v1/attempts/{attempt_id}/claim",
  "PATCH /api/v1/attempts/{attempt_id}/responses",
  "GET /api/v1/attempts/{attempt_id}/annotations",
  "PUT /api/v1/attempts/{attempt_id}/annotations",
  "POST /api/v1/attempts/{attempt_id}/submit",
  "GET /api/v1/attempts/{attempt_id}/result",
  "POST /api/v1/attempts/{attempt_id}/reveal",
  "POST /api/v1/attempts/{attempt_id}/retake",
  "POST /api/v1/sync/attempts",
  "GET /api/v1/admin/audit/practice",
];

const PRACTICE_PROGRESS = ["GET /api/v1/history"];

const PRACTICE_INTERNAL = [
  "GET /internal/v1/attempts/{attempt_id}",
  "GET /internal/v1/attempts/{attempt_id}/detail",
  "GET /internal/v1/users/{user_id}/active-exam",
];

const PRACTICE_ERROR_CODES = [
  "EXAM_NOT_ALLOWED",
  "NOT_ALLOWED_IN_EXAM",
  "NOT_IN_EXAM",
  "UNKNOWN_SCOPE",
  "NOT_GRADED",
  "NOTHING_TO_RETAKE",
  "ACTIVE_ATTEMPT_EXISTS",
  "TEST_WITHDRAWN",
  "INVALID_TRANSITION",
  "EVENT_SEQ_CONFLICT",
  "ATTEMPT_LEASE_LOST",
  "ALREADY_SUBMITTED",
  "ANNOTATIONS_OUTDATED",
  "SECTION_LOCKED",
  "NOT_SUBMITTED",
];

const LEASE_EXEMPT = [
  "POST /api/v1/attempts/{attempt_id}/heartbeat",
  "POST /api/v1/attempts/{attempt_id}/events",
];

function practiceDoc(): ContentDoc {
  return docOf("practice");
}

function practiceOp(id: string): Json {
  const found = operations(practiceDoc()).find((o) => o.op["operationId"] === id);
  if (found === undefined) throw new Error(`no operation ${id}`);
  return found.op;
}

function practiceSchema(name: string): Json {
  return asJson(asJson(practiceDoc().components["schemas"])[name]);
}

function requestSchemaOf(op: Json): unknown {
  return asJson(asJson(asJson(op["requestBody"])["content"])["application/json"])["schema"];
}

describe("t1_50 practice contract", () => {
  it("t1_50_practice_l1_paths_exact", () => {
    const found = operations(practiceDoc())
      .map((o) => o.label)
      .sort();

    expect(found).toEqual([...PRACTICE_L1, ...PRACTICE_PROGRESS, ...PRACTICE_INTERNAL].sort());
    const text = readSpec("practice");
    for (const left of [
      "/history/compare",
      "/speaking",
      "/recordings",
      "/grades",
      "/submissions",
    ]) {
      expect(text, left).not.toContain(left);
    }
    expect(text.match(/\/admin[^\s:"]*/g)).toEqual(["/admin/audit/practice"]);
    expect(text.match(/\/internal\/[^\s:"]*/g)).toEqual(
      PRACTICE_INTERNAL.map((label) => label.split(" ")[1]),
    );
  });

  it("t1_50_every_operation_has_example_and_error_codes", () => {
    const doc = practiceDoc();
    for (const { label, path, op } of operations(doc)) {
      if (path === "/health") continue;
      if (op["requestBody"] !== undefined) {
        const body = asJson(asJson(asJson(op["requestBody"])["content"])["application/json"]);
        expect("example" in body || "examples" in body, `${label} request example`).toBe(true);
      }
      for (const [status, response] of Object.entries(asJson(op["responses"]))) {
        if (!status.startsWith("2")) continue;
        const json = asJson(asJson(asJson(response)["content"])["application/json"]);
        if (Object.keys(json).length > 0) {
          expect("example" in json || "examples" in json, `${label} ${status} example`).toBe(true);
        }
      }
    }
    const all = JSON.stringify(doc.paths);
    for (const code of PRACTICE_ERROR_CODES) {
      expect(all, code).toContain(`"code":"${code}"`);
    }
    expect(JSON.stringify(practiceOp("createAttempt")["responses"])).toContain(
      '"field":"target.id"',
    );
  });

  it("t1_50_writes_have_key_and_csrf_except_heartbeat_and_events", () => {
    for (const { label, path, method, op } of operations(practiceDoc())) {
      if (!WRITES.includes(method)) continue;
      const refs = JSON.stringify(op["parameters"] ?? []);
      expect(refs, label).toContain("#/components/parameters/WebRequest");
      if (LEASE_EXEMPT.includes(label)) {
        expect(refs, label).not.toContain("IdempotencyKey");
      } else {
        expect(refs, `${label} ${path}`).toContain("#/components/parameters/IdempotencyKey");
      }
    }
  });

  it("t1_50_house_rule_exempts_only_two_writes", () => {
    const write = (method: string): string => `    ${method}:
      operationId: writeThing
      parameters:
        - name: attempt_id
          in: path
          required: true
          schema:
            type: string
            format: uuid
      responses:
        "204":
          description: ok
${PROBLEM_RESPONSE}`;
    const rules = (path: string, method: string): string[] =>
      checkHouseRules([contractFrom("p.yaml", spec(path, write(method)))]).map((v) => v.rule);

    expect(rules("/api/v1/attempts/{attempt_id}/heartbeat", "post")).toEqual([]);
    expect(rules("/api/v1/attempts/{attempt_id}/events", "post")).toEqual([]);
    expect(rules("/api/v1/attempts/{attempt_id}/leave", "post")).toContain("idempotency-key");
    expect(rules("/api/v1/attempts/{attempt_id}/events", "put")).toContain("idempotency-key");
    expect(rules("/api/v1/attempts/{attempt_id}/heartbeat", "patch")).toContain("idempotency-key");
    expect(rules("/api/v1/things/{attempt_id}/heartbeat", "post")).toContain("idempotency-key");
    expect(checkHouseRules(readContracts())).toEqual([]);
  });

  it("t1_50_security_every_operation_uses_cookie_or_bearer", () => {
    for (const { label, path, op } of operations(practiceDoc())) {
      if (path === "/health") continue;
      if (PRACTICE_INTERNAL.includes(label)) {
        expect(op["security"], label).toEqual([{ serviceToken: [] }]);
      } else {
        expect(op["security"], label).toEqual([{ cookieAuth: [] }, { bearerAuth: [] }]);
      }
    }
  });

  it("t1_50_content_has_no_answers_at_any_depth", () => {
    const doc = practiceDoc();
    const names = propertyNames(doc, { $ref: "#/components/schemas/AttemptContent" });

    expect(names.length).toBeGreaterThan(10);
    for (const banned of [
      "accepted",
      "accepted_set",
      "answers",
      "answer",
      "answer_key",
      "evidence",
      "transcript",
      "words",
      "explanation",
      "key",
      "value",
      "correct",
    ]) {
      expect(names, banned).not.toContain(banned);
    }
  });

  it("t1_50_content_is_compatible_with_content_snapshot", () => {
    const snapshot = asJson(asJson(asJson(contentDoc().components["schemas"])["Snapshot"]));
    const content = practiceSchema("AttemptContent");
    const shape = (node: unknown): unknown => {
      const object = asJson(node);
      const properties = asJson(object["properties"]);
      const items = asJson(object["items"]);
      return {
        required: object["required"] ?? null,
        properties: Object.fromEntries(
          Object.entries(properties).map(([name, child]) => [name, shape(child)]),
        ),
        items: Object.keys(items).length > 0 ? shape(items) : null,
      };
    };
    // The topic of a part is kept for the statistics and never sent to the exam client.
    const internalOnly: Record<string, string> = { parts: "topic" };
    for (const name of ["parts", "audio", "questions", "rules"]) {
      const ours = asJson(asJson(content["properties"])[name]);
      const theirs = structuredClone(asJson(asJson(snapshot["properties"])[name]));
      const internal = internalOnly[name];
      if (internal !== undefined) {
        const items = asJson(asJson(theirs["items"])["properties"]);
        expect(Object.keys(items), name).toContain(internal);
        Reflect.deleteProperty(items, internal);
      }
      expect(shape(ours), name).toEqual(shape(theirs));
    }
    expect(content["required"]).toEqual(
      expect.arrayContaining(["attempt_id", "version_id", "section_id", "skill"]),
    );
  });

  it("t1_50_lease_token_only_where_a_lease_is_given_or_sent", () => {
    const has = (name: string): boolean =>
      propertyNames(practiceDoc(), { $ref: `#/components/schemas/${name}` }).includes(
        "lease_token",
      );
    expect(has("AttemptCreated")).toBe(true);
    expect(has("AttemptClaimed")).toBe(true);
    for (const name of ["AttemptStatus", "AttemptContent", "SaveResult", "AttemptResult"]) {
      expect(has(name), name).toBe(false);
    }
    const getAttempt = JSON.stringify(practiceOp("getAttempt")["responses"]);
    expect(getAttempt).not.toContain("lease_token");
    for (const id of [
      "postAttemptEvent",
      "sendAttemptHeartbeat",
      "leaveAttempt",
      "saveAttemptResponses",
      "putAttemptAnnotations",
      "submitAttempt",
    ]) {
      expect(propertyNames(practiceDoc(), requestSchemaOf(practiceOp(id))), id).toContain(
        "lease_token",
      );
    }
  });

  it("t1_50_no_user_id_in_any_request_body", () => {
    for (const { label, op } of operations(practiceDoc())) {
      if (op["requestBody"] === undefined) continue;
      expect(propertyNames(practiceDoc(), requestSchemaOf(op)), label).not.toContain("user_id");
    }
  });

  it("t1_50_audio_times_are_integer_ms_and_never_null", () => {
    const doc = practiceDoc();
    const found: string[] = [];
    const walk = (node: unknown): void => {
      if (Array.isArray(node)) {
        node.forEach(walk);
        return;
      }
      if (typeof node !== "object" || node === null) return;
      for (const [key, value] of Object.entries(node as Json)) {
        if (key === "properties") {
          for (const [name, spec] of Object.entries(asJson(value))) {
            if (name.endsWith("_ms")) {
              expect(spec, name).toMatchObject({ type: "integer", format: "int32" });
              expect(asJson(spec)["minimum"] as number, name).toBeGreaterThanOrEqual(0);
              found.push(name);
            }
          }
        }
        if (key !== "example" && key !== "examples") walk(value);
      }
    };
    walk(doc);
    for (const name of [
      "remaining_ms",
      "audio_pos_ms",
      "duration_ms",
      "start_ms",
      "end_ms",
      "total_ms",
      "review_ms",
    ]) {
      expect(found, name).toContain(name);
    }
    const status = practiceSchema("AttemptStatus");
    expect(status["required"]).not.toContain("remaining_ms");
    expect(status["required"]).not.toContain("audio_pos_ms");
  });

  it("t1_50_ops_merge_rules_are_in_the_contract", () => {
    const op = practiceSchema("ResponseOp");
    expect(op["required"]).toEqual(
      expect.arrayContaining(["op_id", "seq", "question_id", "value", "client_ts"]),
    );
    expect(asJson(asJson(op["properties"])["op_id"])["format"]).toBe("uuid");
    const rejected = practiceSchema("RejectedOp");
    expect(asJson(asJson(rejected["properties"])["reason"])["enum"]).toEqual([
      "STALE",
      "SEQ_CONFLICT",
      "FUTURE_TIMESTAMP",
      "UNKNOWN_QUESTION",
      "INVALID_VALUE",
      "REVEALED",
    ]);
    expect(practiceSchema("SaveResult")["required"]).toEqual(
      expect.arrayContaining(["applied", "rejected", "version"]),
    );
    const description = String(practiceOp("saveAttemptResponses")["description"]);
    expect(description).toContain("highest `seq`");
    expect(description).toContain("first received");
  });

  it("t1_50_states_and_flags_are_complete", () => {
    expect(practiceSchema("AttemptState")["enum"]).toEqual([
      "created",
      "sound_check",
      "listening",
      "review_2min",
      "submitted",
      "graded",
      "interrupted",
      "expired",
      "practicing",
    ]);
    expect(practiceSchema("AttemptFlag")["enum"]).toEqual([
      "INTERRUPTED",
      "INTERRUPT_LIMIT_EXCEEDED",
      "TIMED_OUT",
      "INCOMPLETE_TEST",
      "RETAKE",
      "GROUP_SELECTION",
      "AI_ANSWER_KEY",
    ]);
    const result = asJson(practiceSchema("AttemptResult")["properties"]);
    expect(asJson(result["band"])["multipleOf"]).toBe(0.5);
    expect(asJson(result["band_estimate"])["enum"]).toEqual([true]);
    const question = asJson(practiceSchema("ResultQuestion")["properties"]);
    expect(asJson(question["reason"])["enum"]).toEqual([
      "SPELLING",
      "WORD_LIMIT",
      "WRONG",
      "EMPTY",
    ]);
  });

  it("t1_50_path_params_and_active_attempt_problem", () => {
    for (const { label, op, path } of operations(practiceDoc())) {
      for (const parameter of (op["parameters"] ?? []) as Json[]) {
        if (parameter["in"] === "path") {
          const expected =
            path === "/internal/v1/users/{user_id}/active-exam" ? "user_id" : "attempt_id";
          expect(parameter["name"], label).toBe(expected);
          expect(asJson(parameter["schema"])["format"], `${label} ${path}`).toBe("uuid");
        }
      }
    }
    const responses = asJson(practiceOp("createAttempt")["responses"]);
    const schema = JSON.stringify(
      asJson(asJson(asJson(asJson(responses["409"])["content"])["application/problem+json"]))[
        "schema"
      ],
    );
    expect(schema).toContain("#/components/schemas/Problem");
    expect(schema).toContain('"attempt_id":{"type":"string","format":"uuid"}');
  });

  it("t1_50_result_is_not_cacheable", () => {
    const ok = asJson(asJson(practiceOp("getAttemptResult")["responses"])["200"]);
    expect(Object.keys(asJson(ok["headers"]))).toContain("Cache-Control");
  });

  it("t1_50_app_client_has_practice_calls_and_no_internal", () => {
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/attempts");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/attempts/{attempt_id}/responses");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/sync/attempts");
    expectTypeOf<"/health">().not.toExtend<keyof PublicPracticeCheck>();
    expectTypeOf<PracticeComponents["schemas"]["AttemptState"]>().toBeString();
  });
});

describe("t1_51 contract additions", () => {
  it("t1_51_contract_snapshot_has_user_id_410_segments_and_no_timer_in_example", () => {
    const content = contentDoc();
    const op = asJson(
      operations(content).find((o) => o.op["operationId"] === "createSnapshot")?.op,
    );
    const request = asJson(requestSchemaOf(op));
    expect(request["required"]).toEqual(expect.arrayContaining(["section_id", "user_id"]));
    const responses = asJson(op["responses"]);
    expect(Object.keys(responses)).toEqual(expect.arrayContaining(["200", "404", "410", "422"]));
    expect(JSON.stringify(responses["410"])).toContain("TEST_WITHDRAWN");
    expect(String(op["description"])).toMatch(/MISSING_AUDIO/);

    const segmentNames = (audio: Json): string[] => {
      const items = asJson(audio["items"]);
      const segments = asJson(asJson(items["properties"])["segments"]);
      expect(segments["type"]).toBe("array");
      expect(asJson(items)["required"]).not.toContain("segments");
      return Object.keys(asJson(asJson(segments["items"])["properties"])).sort();
    };
    const wanted = ["duration_ms", "kind", "play_start_ms", "source_end_ms", "source_start_ms"];
    const snapshot = asJson(asJson(content.components["schemas"])["Snapshot"]);
    expect(segmentNames(asJson(asJson(snapshot["properties"])["audio"]))).toEqual(wanted);
    expect(
      segmentNames(asJson(asJson(practiceSchema("AttemptContent")["properties"])["audio"])),
    ).toEqual(wanted);
    const attemptAudio = practiceSchema("AttemptAudio");
    expect(Object.keys(asJson(attemptAudio["properties"]))).toContain("segments");
    const created = asJson(practiceSchema("AttemptCreated")["allOf"]);
    expect(JSON.stringify(created)).toContain("#/components/schemas/AttemptAudio");

    const ok = asJson(asJson(asJson(asJson(responses["200"])["content"])["application/json"]));
    expect(JSON.stringify(ok["example"])).not.toContain("timer_minutes");
    expect(JSON.stringify(ok["example"])).toContain("segments");

    const testDetail = asJson(asJson(content.components["schemas"])["TestDetail"]);
    const sectionItem = asJson(asJson(asJson(testDetail["properties"])["sections"])["items"]);
    expect(sectionItem["required"]).toContain("id");
    expect(asJson(asJson(sectionItem["properties"])["id"])).toMatchObject({
      type: "string",
      format: "uuid",
    });
    const getTest = asJson(operations(content).find((o) => o.op["operationId"] === "getTest")?.op);
    const getTestOk = asJson(
      asJson(asJson(asJson(getTest["responses"])["200"])["content"])["application/json"],
    );
    const exampleSections = asJson(getTestOk["example"])["sections"] as Json[];
    expect(exampleSections.length).toBeGreaterThan(0);
    for (const section of exampleSections) {
      expect(typeof asJson(section)["id"]).toBe("string");
    }
    expectTypeOf<
      ContentComponents["schemas"]["TestDetail"]["sections"][number]["id"]
    >().toEqualTypeOf<string>();
  });
});

function resolveRef(doc: ContentDoc, node: unknown): Json {
  let current = asJson(node);
  while (typeof current["$ref"] === "string") {
    let target: unknown = doc;
    for (const part of current["$ref"].replace(/^#\//, "").split("/")) {
      target = asJson(target)[part];
    }
    current = asJson(target);
  }
  return current;
}

/** Small structural check of an example against a schema: types, required, enums, one-of. */
function exampleProblems(doc: ContentDoc, schema: unknown, value: unknown, at: string): string[] {
  const node = resolveRef(doc, schema);
  if (Array.isArray(node["allOf"])) {
    return (node["allOf"] as unknown[]).flatMap((part) => exampleProblems(doc, part, value, at));
  }
  if (Array.isArray(node["oneOf"])) {
    const options = (node["oneOf"] as unknown[]).map((part) =>
      exampleProblems(doc, part, value, at),
    );
    return options.some((found) => found.length === 0) ? [] : options.flat();
  }
  const type = node["type"];
  const found: string[] = [];
  if (Array.isArray(node["enum"]) && !(node["enum"] as unknown[]).includes(value)) {
    found.push(`${at}: not in enum`);
  }
  if (type === "object") {
    if (typeof value !== "object" || value === null || Array.isArray(value)) {
      return [`${at}: not an object`];
    }
    const object = value as Json;
    const properties = asJson(node["properties"]);
    for (const name of (node["required"] ?? []) as string[]) {
      if (!(name in object)) found.push(`${at}.${name}: missing`);
    }
    for (const [name, child] of Object.entries(object)) {
      if (name in properties) {
        found.push(...exampleProblems(doc, properties[name], child, `${at}.${name}`));
      } else if (node["additionalProperties"] === false) {
        found.push(`${at}.${name}: unknown`);
      }
    }
  } else if (type === "array") {
    if (!Array.isArray(value)) return [`${at}: not an array`];
    value.forEach((item, index) => {
      found.push(...exampleProblems(doc, node["items"], item, `${at}[${String(index)}]`));
    });
  } else if (type === "integer" && !Number.isInteger(value)) {
    found.push(`${at}: not an integer`);
  } else if (type === "string" && typeof value !== "string") {
    found.push(`${at}: not a string`);
  } else if (type === "boolean" && typeof value !== "boolean") {
    found.push(`${at}: not a boolean`);
  }
  return found;
}

function okExample(op: Json, status: string): unknown {
  const content = asJson(
    asJson(asJson(asJson(op["responses"])[status])["content"])["application/json"],
  );
  return content["example"];
}

describe("t2_20 practice mode contract", () => {
  const doc = practiceDoc();

  it("t2_20_contract_new_paths_exist_and_are_guarded_writes", () => {
    const found = operations(doc).map((o) => o.label);
    expect(found).toContain("POST /api/v1/attempts/{attempt_id}/reveal");
    expect(found).toContain("POST /api/v1/attempts/{attempt_id}/retake");
    for (const id of ["revealAttemptAnswers", "retakeAttempt"]) {
      const refs = JSON.stringify(practiceOp(id)["parameters"]);
      expect(refs, id).toContain("IdempotencyKey");
      expect(refs, id).toContain("WebRequest");
    }
    expect(propertyNames(doc, requestSchemaOf(practiceOp("revealAttemptAnswers")))).toContain(
      "lease_token",
    );
    expect(propertyNames(doc, requestSchemaOf(practiceOp("retakeAttempt")))).not.toContain(
      "lease_token",
    );
  });

  it("t2_20_contract_enums_and_request_options", () => {
    expect(practiceSchema("AttemptState")["enum"]).toContain("practicing");
    expect(practiceSchema("AttemptFlag")["enum"]).toEqual(
      expect.arrayContaining(["RETAKE", "GROUP_SELECTION"]),
    );
    expect(asJson(asJson(practiceSchema("RejectedOp")["properties"])["reason"])["enum"]).toContain(
      "REVEALED",
    );
    expect(practiceSchema("RevealPolicy")["enum"]).toEqual([
      "after_group",
      "after_question",
      "at_end",
    ]);
    const options = asJson(practiceSchema("AttemptOptions")["properties"]);
    expect(options["timer_ms"]).toMatchObject({ minimum: 60000, maximum: 14400000 });
    const target = asJson(asJson(practiceSchema("CreateAttemptRequest")["properties"])["target"]);
    const kinds = (target["oneOf"] as Json[]).map(
      (one) => asJson(asJson(asJson(one["properties"])["type"])["enum"])[0] as string,
    );
    expect(kinds).toEqual(["section", "question_groups"]);
    const groups = asJson(
      asJson(asJson(asJson((target["oneOf"] as Json[])[1])["properties"])["positions"]),
    );
    expect(groups).toMatchObject({ minItems: 1, maxItems: 50, uniqueItems: true });
    const description = String(practiceOp("createAttempt")["description"]);
    expect(description).toContain("NOT_ALLOWED_IN_EXAM");
    expect(description).not.toContain("Slice 1 allows");
    expect(readSpec("practice")).not.toContain("PRACTICE_MODE_NOT_AVAILABLE");
  });

  it("t2_20_contract_practice_object_on_status_created_and_claimed", () => {
    for (const name of ["AttemptStatus", "AttemptClaimed"]) {
      const properties = asJson(practiceSchema(name)["properties"]);
      expect(properties["practice"], name).toEqual({
        $ref: "#/components/schemas/PracticeInfo",
      });
      expect(practiceSchema(name)["required"], name).not.toContain("practice");
    }
    const info = practiceSchema("PracticeInfo");
    expect(Object.keys(asJson(info["properties"])).sort()).toEqual([
      "retake_of",
      "reveal",
      "revealed",
      "selection",
      "timer_ms",
    ]);
    const revealed = practiceSchema("RevealedQuestion");
    expect(revealed["required"]).toEqual(["question_id", "number", "answered"]);
    expect(Object.keys(asJson(revealed["properties"])).sort()).toEqual([
      "answered",
      "correct",
      "number",
      "question_id",
    ]);
    expect(
      propertyNames(doc, { $ref: "#/components/schemas/RevealResult" }).filter((name) =>
        ["accepted", "key", "evidence", "transcript", "given", "value"].includes(name),
      ),
    ).toEqual([]);
  });

  it("t2_20_contract_reveal_and_retake_answers_and_examples", () => {
    const reveal = practiceOp("revealAttemptAnswers");
    expect(Object.keys(asJson(reveal["responses"]))).toEqual(
      expect.arrayContaining(["200", "403", "404", "409", "422", "503"]),
    );
    expect(JSON.stringify(reveal["responses"])).toContain("Retry-After");
    const retake = practiceOp("retakeAttempt");
    expect(Object.keys(asJson(retake["responses"]))).toEqual(
      expect.arrayContaining(["200", "201", "404", "409", "410", "422"]),
    );
    const all = JSON.stringify(doc.paths);
    for (const code of ["NOT_IN_EXAM", "ALREADY_SUBMITTED", "NOT_GRADED", "NOTHING_TO_RETAKE"]) {
      expect(all, code).toContain(`"code":"${code}"`);
    }
    expect(all).toContain('"code":"UNKNOWN_SCOPE"');
  });

  it("t2_20_contract_examples_validate_and_the_exam_example_still_does", () => {
    const create = practiceOp("createAttempt");
    const body = asJson(
      asJson(asJson(asJson(create["requestBody"])["content"])["application/json"])["examples"],
    );
    for (const [name, one] of Object.entries(body)) {
      expect(
        exampleProblems(
          doc,
          { $ref: "#/components/schemas/CreateAttemptRequest" },
          asJson(one)["value"],
          name,
        ),
        name,
      ).toEqual([]);
    }
    expect(
      exampleProblems(
        doc,
        { $ref: "#/components/schemas/AttemptCreated" },
        okExample(create, "201"),
        "exam201",
      ),
    ).toEqual([]);
    const retake = practiceOp("retakeAttempt");
    for (const status of ["200", "201"]) {
      expect(
        exampleProblems(
          doc,
          { $ref: "#/components/schemas/AttemptCreated" },
          okExample(retake, status),
          `retake${status}`,
        ),
        status,
      ).toEqual([]);
    }
    const reveal = practiceOp("revealAttemptAnswers");
    expect(
      exampleProblems(
        doc,
        { $ref: "#/components/schemas/RevealResult" },
        okExample(reveal, "200"),
        "reveal",
      ),
    ).toEqual([]);
    const requestExample = (op: Json): unknown =>
      asJson(asJson(asJson(op["requestBody"])["content"])["application/json"])["example"];
    expect(
      exampleProblems(
        doc,
        { $ref: "#/components/schemas/RevealRequest" },
        requestExample(reveal),
        "revealRequest",
      ),
    ).toEqual([]);
    expect(
      exampleProblems(
        doc,
        { $ref: "#/components/schemas/RetakeRequest" },
        requestExample(retake),
        "retakeRequest",
      ),
    ).toEqual([]);
  });

  it("t2_20_contract_generated_types_have_the_new_calls", () => {
    expectTypeOf<PracticeComponents["schemas"]["AttemptState"]>().toExtend<string>();
    expectTypeOf<"practicing">().toExtend<PracticeComponents["schemas"]["AttemptState"]>();
    expectTypeOf<"RETAKE">().toExtend<PracticeComponents["schemas"]["AttemptFlag"]>();
    expectTypeOf<"REVEALED">().toExtend<
      NonNullable<PracticeComponents["schemas"]["RejectedOp"]["reason"]>
    >();
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/attempts/{attempt_id}/reveal");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/attempts/{attempt_id}/retake");
  });
});

describe("t2_24 regrade contract", () => {
  const doc = practiceDoc();

  it("t2_24_contract_result_has_an_optional_regrade_object", () => {
    const schema = practiceSchema("AttemptResult");
    expect((schema["required"] as string[]).includes("regrade")).toBe(false);
    expect(Object.keys(asJson(schema["properties"]))).toContain("regrade");
    const regrade = practiceSchema("AttemptRegrade");
    expect(regrade["required"]).toEqual(["correction_id", "regraded_at", "previous"]);
    const previous = asJson(asJson(regrade["properties"])["previous"]);
    expect(previous["required"]).toEqual(["grade_version", "raw", "max"]);
    expect(Object.keys(asJson(previous["properties"]))).toContain("band");
  });

  it("t2_24_contract_old_example_validates_and_so_does_the_regrade_one", () => {
    const old = okExample(practiceOp("getAttemptResult"), "200");
    expect(
      exampleProblems(doc, { $ref: "#/components/schemas/AttemptResult" }, old, "old"),
    ).toEqual([]);
    const regrade = practiceSchema("AttemptRegrade")["example"];
    expect(
      exampleProblems(doc, { $ref: "#/components/schemas/AttemptRegrade" }, regrade, "regrade"),
    ).toEqual([]);
    const regraded = { ...asJson(old), grade_version: 2, raw: 23, regrade };
    expect(
      exampleProblems(doc, { $ref: "#/components/schemas/AttemptResult" }, regraded, "full"),
    ).toEqual([]);
    expect(
      exampleProblems(
        doc,
        { $ref: "#/components/schemas/AttemptRegrade" },
        { correction_id: "x", previous: { grade_version: 1 } },
        "bad",
      ).length,
    ).toBeGreaterThan(0);
  });

  it("t2_24_contract_generated_type_has_the_regrade_field", () => {
    expectTypeOf<PracticeComponents["schemas"]["AttemptResult"]>().toHaveProperty("regrade");
    expectTypeOf<
      NonNullable<PracticeComponents["schemas"]["AttemptResult"]["regrade"]>["correction_id"]
    >().toBeString();
  });
});

type PublicPracticeCheck = Pick<AppPaths, "/api/v1/attempts">;

const LEARNING_OPERATION_IDS = [
  "learningHealth",
  "listLearningAudit",
  "listDiagnosisQueue",
  "getDiagnosisPrompt",
  "suggestDiagnosisCause",
  "saveDiagnosis",
  "saveDictation",
  "getListeningLevel",
  "placeListeningLevel",
  "getListeningSuggested",
  "getSectionTranscript",
  "translateSectionSentences",
  "recordActivity",
  "listErrorPatterns",
  "getErrorPattern",
  "setErrorPatternStatus",
  "updateError",
  "disputeError",
  "withdrawErrorDispute",
  "getErrorStats",
  "lookupWord",
  "listCards",
  "createCard",
  "getCard",
  "updateCard",
  "deleteCard",
  "restoreCard",
  "addCardContext",
  "setCardState",
  "verifyCardWithCambridge",
  "autofillCard",
  "getCardClips",
  "previewCardImport",
  "commitCardImport",
  "getReviewQueue",
  "syncReviews",
  "listDecks",
  "createDeck",
  "getDeck",
  "updateDeck",
  "deleteDeck",
  "addDeckCards",
  "startGameRound",
  "getVocabProgress",
  "listCollocations",
  "createCollocation",
  "getCollocation",
  "updateCollocation",
  "deleteCollocation",
  "restoreCollocation",
  "listCollocationSuggestions",
  "startCollocationSession",
  "answerCollocationStep",
  "getCollocationProgress",
  "getGrammarToday",
  "listGrammarTopics",
  "setGrammarOrder",
  "getGrammarLesson",
  "startGrammarSession",
  "getGrammarSession",
  "updateGrammarSession",
  "answerGrammarExercise",
  "disputeGrammarFeedback",
  "withdrawGrammarDispute",
  "reportGrammarExercise",
  "getGrammarPlacement",
  "placeGrammarLevel",
  "searchGrammar",
  "getDailySession",
  "updateDailySession",
  "saveDailyItemProgress",
  "rebuildDailySession",
  "getStudyPlan",
  "saveStudyPlan",
  "startGuidedSession",
  "getGuidedSession",
  "updateGuidedSession",
  "getProgressOverview",
  "getSkillProgress",
  "getGrammarProgress",
  "listReports",
  "getReport",
  "exportProgress",
  "exportErrors",
  "getStreak",
  "getRewards",
  "updateRewards",
  "chooseWeeklyChallenge",
  "compensateStreak",
  "listNotifications",
  "markNotificationsRead",
  "snoozeNotification",
  "getNotificationSettings",
  "saveNotificationSettings",
  "addPushSubscription",
  "removePushSubscription",
  "setChannelOrder",
  "testNotification",
  "createTelegramLink",
  "removeTelegramLink",
  "createCalendarFeed",
  "removeCalendarFeed",
  "pushSyncChanges",
  "getSyncChanges",
  "getSyncPack",
];

const LEARNING_PROBLEM_CODES = [
  "NOT_GRADED",
  "EXAM_IN_PROGRESS",
  "NO_TRANSCRIPT",
  "NOT_A_WRONG_ANSWER",
  "INVALID_CAUSE",
  "INVALID_CODE",
  "INVALID_BLANK_REASON",
  "INVALID_STATUS_CHANGE",
  "IDEMPOTENCY_MISMATCH",
  "UNKNOWN_SENTENCE",
  "PHRASE_NOT_IN_SENTENCE",
  "WRONG_STEP",
];

function isJson(value: unknown): value is Json {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function learningDoc(): Json {
  return parse(readSpec("learning")) as Json;
}

function learningSchemas(doc: Json): Json {
  const components = doc["components"];
  const schemas = isJson(components) ? components["schemas"] : undefined;
  return isJson(schemas) ? schemas : {};
}

interface LearningOperation {
  label: string;
  operationId: string;
  operation: Json;
}

function learningOperations(doc: Json): LearningOperation[] {
  const found: LearningOperation[] = [];
  const paths = doc["paths"];
  for (const [path, item] of Object.entries(isJson(paths) ? paths : {})) {
    for (const method of ["get", "post", "put", "patch", "delete"]) {
      const operation = isJson(item) ? item[method] : undefined;
      if (isJson(operation)) {
        found.push({
          label: `${method.toUpperCase()} ${path}`,
          operationId: String(operation["operationId"]),
          operation,
        });
      }
    }
  }
  return found;
}

function derefLearning(doc: Json, node: unknown): unknown {
  if (isJson(node) && typeof node["$ref"] === "string") {
    let current: unknown = doc;
    for (const part of node["$ref"].replace(/^#\//, "").split("/")) {
      current = isJson(current) ? current[part] : undefined;
    }
    return current;
  }
  return node;
}

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const DATE_TIME_RE = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$/;

/** Returns the problems found when `value` is checked against `schema`; an empty list means it fits. */
function checkAgainst(doc: Json, schema: unknown, value: unknown, where: string): string[] {
  const resolved = derefLearning(doc, schema);
  if (!isJson(resolved)) {
    return [`${where}: schema not found`];
  }
  if (Array.isArray(resolved["oneOf"])) {
    const branches = (resolved["oneOf"] as unknown[]).map((b) =>
      checkAgainst(doc, b, value, where),
    );
    return branches.some((b) => b.length === 0)
      ? []
      : [`${where}: no oneOf branch fits`, ...branches.flat()];
  }
  const problems: string[] = [];
  const types = ([] as unknown[]).concat(resolved["type"] ?? []).map(String);
  if (value === null) {
    return types.includes("null") ? [] : [`${where}: null is not allowed`];
  }
  const actual = Array.isArray(value)
    ? "array"
    : typeof value === "number"
      ? Number.isInteger(value)
        ? "integer"
        : "number"
      : typeof value;
  if (
    types.length > 0 &&
    !types.some((t) => t === actual || (t === "number" && actual === "integer"))
  ) {
    return [`${where}: expected ${types.join("|")}, got ${actual}`];
  }
  if (Array.isArray(resolved["enum"]) && !resolved["enum"].includes(value)) {
    problems.push(`${where}: ${JSON.stringify(value)} is not in the enum`);
  }
  if (typeof value === "string") {
    if (typeof resolved["pattern"] === "string" && !new RegExp(resolved["pattern"]).test(value)) {
      problems.push(`${where}: does not match ${resolved["pattern"]}`);
    }
    if (resolved["format"] === "uuid" && !UUID_RE.test(value)) {
      problems.push(`${where}: not a uuid`);
    }
    if (resolved["format"] === "date-time" && !DATE_TIME_RE.test(value)) {
      problems.push(`${where}: not a date-time`);
    }
    if (typeof resolved["maxLength"] === "number" && value.length > resolved["maxLength"]) {
      problems.push(`${where}: longer than ${String(resolved["maxLength"])}`);
    }
    if (typeof resolved["minLength"] === "number" && value.length < resolved["minLength"]) {
      problems.push(`${where}: shorter than ${String(resolved["minLength"])}`);
    }
  }
  if (typeof value === "number") {
    if (typeof resolved["minimum"] === "number" && value < resolved["minimum"]) {
      problems.push(`${where}: below ${String(resolved["minimum"])}`);
    }
    if (typeof resolved["maximum"] === "number" && value > resolved["maximum"]) {
      problems.push(`${where}: above ${String(resolved["maximum"])}`);
    }
  }
  if (Array.isArray(value)) {
    if (typeof resolved["maxItems"] === "number" && value.length > resolved["maxItems"]) {
      problems.push(`${where}: more than ${String(resolved["maxItems"])} items`);
    }
    if (typeof resolved["minItems"] === "number" && value.length < resolved["minItems"]) {
      problems.push(`${where}: fewer than ${String(resolved["minItems"])} items`);
    }
    value.forEach((item: unknown, index) => {
      problems.push(...checkAgainst(doc, resolved["items"], item, `${where}[${String(index)}]`));
    });
  }
  if (isJson(value)) {
    const properties = isJson(resolved["properties"]) ? resolved["properties"] : {};
    for (const name of Array.isArray(resolved["required"]) ? resolved["required"] : []) {
      if (!(String(name) in value)) {
        problems.push(`${where}: missing required ${String(name)}`);
      }
    }
    for (const [name, child] of Object.entries(value)) {
      if (name in properties) {
        problems.push(...checkAgainst(doc, properties[name], child, `${where}.${name}`));
      }
    }
  }
  return problems;
}

function jsonContentOf(doc: Json, holder: unknown): Json | undefined {
  const resolved = derefLearning(doc, holder);
  const content = isJson(resolved) ? resolved["content"] : undefined;
  const json = isJson(content) ? content["application/json"] : undefined;
  return isJson(json) ? json : undefined;
}

/** Every (name, schema, example) of the JSON bodies of one operation. */
function exampleCases(doc: Json, op: LearningOperation) {
  const cases: { where: string; schema: unknown; value: unknown }[] = [];
  const bodies: [string, Json | undefined][] = [
    [
      "request",
      jsonContentOf(doc, isJson(op.operation["requestBody"]) ? op.operation["requestBody"] : {}),
    ],
  ];
  const responses = isJson(op.operation["responses"]) ? op.operation["responses"] : {};
  for (const [status, response] of Object.entries(responses)) {
    if (status.startsWith("2")) {
      bodies.push([status, jsonContentOf(doc, response)]);
    }
  }
  for (const [name, body] of bodies) {
    if (body === undefined) {
      continue;
    }
    if ("example" in body) {
      cases.push({ where: `${op.label} ${name}`, schema: body["schema"], value: body["example"] });
    }
    if (isJson(body["examples"])) {
      for (const [key, entry] of Object.entries(body["examples"])) {
        cases.push({
          where: `${op.label} ${name} ${key}`,
          schema: body["schema"],
          value: isJson(entry) ? entry["value"] : undefined,
        });
      }
    }
  }
  return cases;
}

describe("t2_26 content labels, trash and AI lessons", () => {
  const parameterNames = (op: Json): string[] =>
    ((op["parameters"] ?? []) as Json[]).map((p) => String(p["name"] ?? p["$ref"]));

  it("t2_26_list_tests_takes_done_and_the_items_carry_the_labels", () => {
    expect(parameterNames(contentOp("listTests"))).toContain("done");
    const schemas = contentDoc().components["schemas"] as Json;
    for (const name of ["TestSummary", "TestDetail"]) {
      const properties = asJson(asJson(schemas[name])["properties"]);
      expect(Object.keys(properties), name).toEqual(
        expect.arrayContaining(["topic", "classification"]),
      );
    }
    expect(Object.keys(asJson(asJson(schemas["ImportSummary"])["properties"]))).toContain("stale");
    const classification = asJson(schemas["Classification"]);
    expect(classification["enum"]).toEqual(["none", "pending", "done", "needs_check"]);
  });

  it("t2_26_update_test_is_closed_and_needs_the_key", () => {
    const op = contentOp("updateTest");
    expect(JSON.stringify(op["parameters"])).toContain("#/components/parameters/IdempotencyKey");
    const schemas = contentDoc().components["schemas"] as Json;
    const request = asJson(schemas["UpdateTestRequest"]);
    expect(request["additionalProperties"]).toBe(false);
    const labels = asJson(asJson(request["properties"])["labels"]);
    expect(labels["additionalProperties"]).toBe(false);
    expect(Object.keys(asJson(labels["properties"])).sort()).toEqual(["groups", "parts", "topic"]);
    expect(Object.keys(asJson(op["responses"]))).toEqual(
      expect.arrayContaining(["200", "404", "410", "422"]),
    );
  });

  it("t2_26_trash_calls_and_the_restore_conflict_are_in_the_contract", () => {
    expect(Object.keys(asJson(contentOp("deleteTest")["responses"]))).toContain("204");
    const restore = asJson(contentOp("restoreTest")["responses"]);
    expect(Object.keys(restore)).toEqual(expect.arrayContaining(["200", "404", "409"]));
    const trashed = asJson((contentDoc().components["schemas"] as Json)["TrashedTest"]);
    expect(trashed["required"]).toEqual(
      expect.arrayContaining(["id", "title", "source", "skills", "deleted_at", "purge_at"]),
    );
  });

  it("t2_26_internal_lesson_and_material_calls_are_service_only", () => {
    for (const id of ["getVersionMaterial", "createAiSection", "getSectionCandidates"]) {
      expect(contentOp(id)["security"], id).toEqual([{ serviceToken: [] }]);
    }
    const material = asJson((contentDoc().components["schemas"] as Json)["VersionMaterial"]);
    const text = JSON.stringify(material);
    for (const hidden of ["answer", "accepted", "evidence", "options"]) {
      expect(text, hidden).not.toContain(`"${hidden}"`);
    }
    const lesson = asJson((contentDoc().components["schemas"] as Json)["ListeningLesson"]);
    expect(lesson["additionalProperties"]).toBe(false);
    expect(parameterNames(contentOp("getSectionCandidates"))).toEqual(
      expect.arrayContaining(["user_id", "skill", "level", "limit", "audio"]),
    );
  });
});

describe("t2_02 learning contract", () => {
  const doc = learningDoc();
  const ops = learningOperations(doc);

  it("t2_02_learning_contract_has_the_operations", () => {
    expect(ops.map((o) => o.operationId).sort()).toEqual([...LEARNING_OPERATION_IDS].sort());
    for (const { label } of ops) {
      expect(label.split(" ")[1] ?? "").toMatch(/^\/(api\/v1\/|health$)/);
    }
  });

  it("t2_02_house_rules_pass_for_learning", () => {
    expect(checkHouseRules(readContracts())).toEqual([]);
  });

  it("t2_02_every_operation_has_an_example", () => {
    for (const op of ops.filter((o) => o.operationId !== "learningHealth")) {
      const responses = isJson(op.operation["responses"]) ? op.operation["responses"] : {};
      const success = Object.entries(responses).filter(([status]) => status.startsWith("2"));
      expect(success.length, op.label).toBeGreaterThan(0);
      // A 204 has no body, so there is nothing to give an example of.
      // Every content type counts: a file download shows its example under its own type.
      for (const [status, response] of success.filter(([code]) => code !== "204")) {
        const bodies = Object.values(asJson(asJson(derefLearning(doc, response))["content"]));
        expect(bodies.length, `${op.label} ${status}`).toBeGreaterThan(0);
        for (const body of bodies) {
          expect(
            "example" in asJson(body) || "examples" in asJson(body),
            `${op.label} ${status}`,
          ).toBe(true);
        }
      }
      const request = isJson(op.operation["requestBody"]) ? op.operation["requestBody"] : undefined;
      if (request !== undefined) {
        const body = jsonContentOf(doc, request);
        expect(
          body !== undefined && ("example" in body || "examples" in body),
          `${op.label} request`,
        ).toBe(true);
      }
    }
    const text = readSpec("learning");
    for (const code of LEARNING_PROBLEM_CODES) {
      expect(text, code).toContain(code);
    }
  });

  it("t2_02_examples_match_their_schemas", () => {
    let checked = 0;
    for (const op of ops) {
      for (const c of exampleCases(doc, op)) {
        checked += 1;
        expect(checkAgainst(doc, c.schema, c.value, c.where), c.where).toEqual([]);
      }
    }
    expect(checked).toBeGreaterThanOrEqual(20);

    const schema = {
      type: "object",
      required: ["id", "n"],
      properties: {
        id: { type: "string", format: "uuid" },
        n: { type: "integer", minimum: 1, maximum: 5 },
      },
    };
    const good = { id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12", n: 3 };
    expect(checkAgainst(doc, schema, good, "x")).toEqual([]);
    expect(checkAgainst(doc, schema, { n: 3 }, "x")).not.toEqual([]);
    expect(checkAgainst(doc, schema, { ...good, id: "nope" }, "x")).not.toEqual([]);
    expect(checkAgainst(doc, schema, { ...good, n: 9 }, "x")).not.toEqual([]);
  });

  it("t2_02_example_causes_are_in_the_taxonomy_and_pattern_code_takes_a_slug", () => {
    const allowed = new Set([
      "CARELESS",
      "OTHER",
      "NEEDS_CHECK",
      "SPELLING",
      "TRAP",
      "UNKNOWN_WORD",
      "NOT_HEARD",
      "TOO_FAST",
      "NOT_IN_TIME",
    ]);
    const causeKeys = new Set(["cause", "final_cause", "suggested_cause", "system_cause"]);
    const unknown: string[] = [];
    const walk = (value: unknown, where: string): void => {
      if (Array.isArray(value)) {
        value.forEach((item, index) => {
          walk(item, `${where}[${String(index)}]`);
        });
      } else if (isJson(value)) {
        for (const [key, child] of Object.entries(value)) {
          if (causeKeys.has(key) && typeof child === "string" && !allowed.has(child)) {
            unknown.push(`${where}.${key}=${child}`);
          }
          walk(child, `${where}.${key}`);
        }
      }
    };
    for (const op of ops) {
      for (const c of exampleCases(doc, op)) {
        walk(c.value, c.where);
      }
    }
    expect(unknown).toEqual([]);

    const summary = learningSchemas(doc)["ErrorPatternSummary"];
    const code =
      (isJson(summary) && isJson(summary["properties"]) && summary["properties"]["code"]) || {};
    expect(checkAgainst(doc, code, "FORM_COMPLETION", "code")).toEqual([]);
    expect(checkAgainst(doc, code, "ART-01", "code")).toEqual([]);
    expect(checkAgainst(doc, code, "form completion", "code")).not.toEqual([]);
  });

  it("t2_02_no_system_cause_in_the_save_request", () => {
    const schemas = learningSchemas(doc);
    const names = (name: string): string[] => {
      const schema = schemas[name] as Json | undefined;
      return Object.keys(isJson(schema?.["properties"]) ? schema["properties"] : {});
    };
    expect(names("SaveDiagnosisRequest")).toContain("final_cause");
    expect(names("SaveDiagnosisRequest")).not.toContain("system_cause");
    expect(names("DiagnosisFacts")).not.toContain("system_cause");
    expect(names("Diagnosis")).toContain("system_cause");
  });

  it("t2_02_cause_fields_are_open_strings", () => {
    const schemas = learningSchemas(doc);
    const cause = schemas["CauseCode"] as Json;
    expect(cause["pattern"]).toBeTypeOf("string");
    expect(cause["enum"]).toBeUndefined();
    const stats = schemas["ErrorStats"] as Json;
    const range = (stats["properties"] as Json)["range"] as Json;
    expect(range["enum"]).toEqual(["7d", "30d", "90d"]);
    const summary = schemas["ErrorPatternSummary"] as Json;
    const status = (summary["properties"] as Json)["status"] as Json;
    expect(status["enum"]).toEqual(["new", "fixing", "stable", "fixed", "relapsed"]);
  });

  it("t2_02_app_client_reaches_learning_routes", () => {
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/error-patterns");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/attempts/{attempt_id}/diagnoses");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/listening/sections/{section_id}/transcript");
    expectTypeOf<"/internal/v1/health">().not.toExtend<keyof AppPaths>();
    expectTypeOf<LearningComponents["schemas"]["Diagnosis"]>().toHaveProperty("system_cause");
  });
});

describe("t2_39_ai_media_voices", () => {
  it("t2_39_app_client_reaches_voices_and_not_the_internal_speech_call", () => {
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/voices");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/jobs/{job_id}");
    expectTypeOf<"/internal/v1/tts">().not.toExtend<keyof AppPaths>();
    expectTypeOf<AiMediaComponents["schemas"]["TtsAudio"]>().toHaveProperty("fallback");
    expectTypeOf<AiMediaComponents["schemas"]["TrapMarkOutput"]>().toHaveProperty("questions");
  });
});

describe("t2_06 practice attempt detail contract", () => {
  it("f09_r14_detail_is_internal_uncached_and_has_every_question_field", () => {
    const op = practiceOp("getAttemptDetail");
    expect(op["security"]).toEqual([{ serviceToken: [] }]);
    const parameters = (op["parameters"] ?? []) as Json[];
    expect(parameters.map((p) => [p["name"], p["in"], p["required"]])).toEqual([
      ["attempt_id", "path", true],
      ["user_id", "query", true],
      ["grade_version", "query", false],
    ]);
    const responses = asJson(op["responses"]);
    expect(Object.keys(asJson(asJson(responses["200"])["headers"]))).toContain("Cache-Control");
    expect(JSON.stringify(responses["409"])).toContain('"code":"NOT_GRADED"');
    expect(practiceSchema("AttemptDetail")["required"]).toEqual([
      "attempt_id",
      "user_id",
      "skill",
      "mode",
      "state",
      "section_id",
      "test_id",
      "version_id",
      "grade_version",
      "graded_at",
      "flags",
      "questions",
    ]);
    const question = practiceSchema("DetailQuestion");
    expect(Object.keys(asJson(question["properties"])).sort()).toEqual([
      "accepted",
      "correct",
      "evidence",
      "given",
      "group",
      "number",
      "part",
      "question_id",
      "topic",
      "type",
    ]);
    expect(question["required"]).not.toContain("type");
    expect(question["required"]).not.toContain("topic");
    expectTypeOf<"/internal/v1/attempts/{attempt_id}/detail">().not.toExtend<keyof AppPaths>();
  });
});

describe("t2_28 transcript correction and AI answers contract", () => {
  const contentSchema = (name: string): Json =>
    asJson(asJson(contentDoc().components["schemas"])[name]);

  it("t2_28_contract_transcript_edit_is_owner_only_and_guarded", () => {
    const get = contentOp("getSectionTranscriptForEdit");
    expect(get["security"]).toEqual([{ cookieAuth: [] }, { bearerAuth: [] }]);
    const getResponses = asJson(get["responses"]);
    expect(Object.keys(asJson(asJson(getResponses["200"])["headers"]))).toEqual([
      "ETag",
      "Cache-Control",
    ]);
    expect(JSON.stringify(getResponses["404"])).toContain('"code":"NO_TRANSCRIPT"');

    const patch = contentOp("editSectionTranscript");
    const parameters = (patch["parameters"] ?? []) as Json[];
    const names = parameters.map((p) => p["name"] ?? p["$ref"]);
    expect(names).toContain("If-Match");
    expect(names).toContain("#/components/parameters/IdempotencyKey");
    expect(names).toContain("#/components/parameters/WebRequest");
    const responses = asJson(patch["responses"]);
    for (const status of ["200", "400", "401", "404", "412", "422"]) {
      expect(Object.keys(responses)).toContain(status);
    }
    const request = contentSchema("EditTranscriptRequest");
    expect(asJson(asJson(request["properties"])["ops"])["maxItems"]).toBe(50);
    expect(asJson(asJson(request["properties"])["ops"])["minItems"]).toBe(1);
    expect(asJson(asJson(contentSchema("OpEditSentence")["properties"])["text"])["maxLength"]).toBe(
      1000,
    );
    expect(asJson(contentDoc().paths)["/api/v1/sections/{section_id}/transcript"]).toBeDefined();
  });

  it("t2_28_contract_app_client_reaches_the_two_transcript_calls", () => {
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/sections/{section_id}/transcript");
    expectTypeOf<ContentComponents["schemas"]["EditableTranscript"]>().toHaveProperty("revision");
    expectTypeOf<
      ContentComponents["schemas"]["OpEditSentence"]["op"]
    >().toEqualTypeOf<"edit_sentence">();
  });

  it("t2_28_contract_answer_source_and_codes_are_described", () => {
    const answers = contentSchema("VersionAnswers");
    const item = asJson(asJson(asJson(answers["properties"])["items"])["items"]);
    expect(asJson(asJson(item["properties"])["source"])["enum"]).toEqual([
      "user",
      "original",
      "ai",
    ]);
    const text = readSpec("content");
    for (const code of [
      "PAGE_ROTATION_UNSURE",
      "AI_ANSWERS_UNAVAILABLE",
      "WORD_NOT_SUPPORTED_YET",
      "IMAGE_UNREADABLE",
    ]) {
      expect(text).toContain(code);
    }
  });

  it("t2_28_contract_answer_suggest_has_no_key_in_its_input_or_output", () => {
    const text = readSpec("ai-media");
    expect(text).toContain("- import.answer_suggest");
    const ai = (name: string): Json =>
      asJson(asJson(asJson(parse(text) as Json)["components"])["schemas"])[name] as Json;
    const input = ai("AnswerSuggestInput");
    expect(Object.keys(asJson(input["properties"])).sort()).toEqual([
      "import_id",
      "only_numbers",
      "skill",
    ]);
    expect(input["additionalProperties"]).toBe(false);
    expect(Object.keys(asJson(ai("AnswerSuggestion")["properties"])).sort()).toEqual([
      "answer",
      "confidence",
      "number",
      "question_hash",
      "sentence_ids",
    ]);
    expectTypeOf<AiMediaComponents["schemas"]["AnswerSuggestOutput"]>().toHaveProperty("skipped");
    expectTypeOf<AiMediaComponents["schemas"]["JobKind"]>().toExtend<string>();
  });
});

describe("t2_25 contract: classify, translate and compose", () => {
  it("t2_36_contract_lists_the_new_job_kinds_and_the_translation_call", () => {
    const text = readSpec("ai-media");
    for (const kind of ["import.classify", "translate.sentences", "listening.compose"]) {
      expect(text).toContain(`- ${kind}`);
    }
    for (const name of ["ClassifyOutput", "TranslateOutput", "ComposeOutput", "NotReadyProblem"]) {
      expect(text).toContain(`${name}:`);
    }
    expectTypeOf<"import.classify">().toExtend<AiMediaComponents["schemas"]["JobKind"]>();
    expectTypeOf<"translate.sentences">().toExtend<AiMediaComponents["schemas"]["JobKind"]>();
    expectTypeOf<"listening.compose">().toExtend<AiMediaComponents["schemas"]["JobKind"]>();
    const ops = learningOperations(learningDoc());
    expect(ops.map((o) => o.operationId)).toContain("translateSectionSentences");
    expectTypeOf<LearningComponents["schemas"]["TranslateSentencesRequest"]>().toHaveProperty(
      "sentence_ids",
    );
  });
});

describe("t2_31 contract: YouTube embed, bad files and whole-exam originals", () => {
  const schema = (name: string): Json => asJson(asJson(contentDoc().components["schemas"])[name]);
  const props = (name: string): Json => asJson(schema(name)["properties"]);

  it("t2_31_contract_create_import_takes_a_youtube_part", () => {
    const part = asJson(props("CreateImportRequest")["youtube_part"]);
    expect(part["minimum"]).toBe(1);
    expect(part["maximum"]).toBe(4);
    expect(part["default"]).toBeUndefined();
    expect(String(part["description"])).toContain("Absent means part 1");
    expect(asJson(props("CreateImportRequest")["file_ids"])["minItems"]).toBe(1);
  });

  it("t2_31_contract_youtube_part_stays_optional_in_the_client", () => {
    const body: ContentComponents["schemas"]["CreateImportRequest"] = {
      kind: "test",
      file_ids: ["018f2c1e-7b3a-7cde-8f00-000000000001"],
    };
    expect(body.youtube_part).toBeUndefined();
    expectTypeOf<
      ContentComponents["schemas"]["CreateImportRequest"]["youtube_part"]
    >().toEqualTypeOf<number | undefined>();
  });

  it("t2_31_contract_transcript_ops_for_an_embedded_part", () => {
    const ops = asJson(asJson(props("EditTranscriptRequest")["ops"])["items"]);
    const mapping = asJson(asJson(ops["discriminator"])["mapping"]);
    expect(Object.keys(mapping)).toEqual([
      "edit_sentence",
      "confirm_sentence",
      "paste_transcript",
      "set_sentence_time",
      "clear_sentence_time",
    ]);
    expect(asJson(props("OpPasteTranscript")["text"])["maxLength"]).toBe(200000);
    expect(asJson(props("OpSetSentenceTime")["end_ms"])["maximum"]).toBe(21600000);
    const patch = JSON.stringify(contentOp("editSectionTranscript"));
    expect(patch).toContain("NOT_EMBEDDED");
    expect(patch).toContain("TOO_LARGE");
    expectTypeOf<
      ContentComponents["schemas"]["OpPasteTranscript"]["op"]
    >().toEqualTypeOf<"paste_transcript">();
  });

  it("t2_31_contract_embed_is_served_instead_of_an_audio_link", () => {
    expect(schema("Embed")["required"]).toEqual(["provider", "video_id"]);
    expect(Object.keys(props("SectionTranscript"))).toContain("embeds");
    expect(schema("SectionTranscript")["required"]).not.toContain("embeds");
    expect(JSON.stringify(schema("SectionPreview"))).toContain("#/components/schemas/Embed");
    expect(JSON.stringify(contentOp("createSnapshot"))).toContain("EMBEDDED_AUDIO");
    expect(JSON.stringify(schema("TestDetail"))).toContain("EMBEDDED_AUDIO");
  });

  it("t2_31_contract_a_bad_file_is_named_and_replaced_by_slot", () => {
    const problem = schema("ImportProblem");
    expect(problem["required"]).toEqual([
      "slot",
      "file_id",
      "step",
      "code",
      "fix",
      "status",
      "attempts",
    ]);
    expect(asJson(asJson(problem["properties"])["fix"])["enum"]).toEqual([
      "UPLOAD_AGAIN",
      "SCAN_CLEAN_COPY",
      "RETAKE_PHOTO",
      "UPLOAD_AUDIO_AGAIN",
      "TRY_LATER",
    ]);
    expect(Object.keys(asJson(problem["properties"]))).not.toContain("filename");
    expect(Object.keys(props("ImportState"))).toContain("problems");

    const put = contentOp("putImportFile");
    const names = ((put["parameters"] ?? []) as Json[]).map((p) => p["name"] ?? p["$ref"]);
    expect(names).toContain("slot");
    expect(names).toContain("#/components/parameters/IdempotencyKey");
    const text = JSON.stringify(put);
    for (const code of ["NO_PROBLEM", "DUPLICATE_IMPORT", "REJECTED_AGAIN", "WRONG_KIND"]) {
      expect(text).toContain(code);
    }
    expect(asJson(contentDoc().paths)["/api/v1/imports/{import_id}/files/{slot}"]).toBeDefined();
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/imports/{import_id}/files/{slot}");
  });

  it("t2_31_contract_whole_exam_originals_can_be_moved_and_are_counted", () => {
    const move = contentOp("moveImportOriginals");
    const text = JSON.stringify(move);
    for (const word of ["PAGE_IS_LISTENING", "NOT_A_DRAFT", "Idempotency-Key"]) {
      expect(text.toLowerCase()).toContain(word.toLowerCase());
    }
    const state = asJson(
      asJson(asJson(props("ImportState")["sections"])["additionalProperties"])["properties"],
    );
    expect(Object.keys(state)).toContain("pages");
    const stored = asJson(asJson(props("TestDetail")["stored_originals"])["items"]);
    expect(Object.keys(asJson(stored["properties"]))).toEqual(["skill", "pages"]);
    expect(schema("TestDetail")["required"]).not.toContain("stored_originals");
    expectTypeOf<AppPaths>().toHaveProperty("/api/v1/imports/{import_id}/originals");
  });
});

describe("admin audit contract", () => {
  const AUDITED = ["identity", "content", "practice", "learning", "ai-media"] as const;

  it("f14_r06_every_audited_service_serves_the_same_audit_read", () => {
    const shapes = AUDITED.map((service) => {
      const doc = docOf(service);
      const read = operations(doc).find((o) => o.path === `/api/v1/admin/audit/${service}`);
      const responses = read?.op["responses"] as Record<string, unknown>;

      expect(read?.method, service).toBe("get");
      expect(read?.op["security"], service).toEqual([{ cookieAuth: [] }, { bearerAuth: [] }]);
      expect(Object.keys(responses), service).toEqual(
        expect.arrayContaining(["200", "401", "403", "422"]),
      );
      return JSON.stringify([
        read?.op["parameters"],
        doc.components.schemas["AuditPage"],
        doc.components.schemas["AuditEntry"],
      ]);
    });

    expect(new Set(shapes).size).toBe(1);
  });

  it("f14_r06_no_audit_path_can_write", () => {
    for (const service of AUDITED) {
      const methods = Object.keys(docOf(service).paths[`/api/v1/admin/audit/${service}`] ?? {});

      expect(methods, service).toEqual(["get"]);
    }
  });

  it("f10_r03_a_sign_in_code_may_name_the_account_type", () => {
    const request = JSON.parse(
      JSON.stringify(docOf("identity").paths["/api/v1/auth/otp"]?.["post"]),
    ) as {
      requestBody: {
        content: {
          "application/json": {
            schema: { required: string[]; properties: Record<string, { enum?: string[] }> };
          };
        };
      };
    };
    const schema = request.requestBody.content["application/json"].schema;

    expect(schema.required).toEqual(["email", "locale"]);
    expect(schema.properties["account"]?.enum).toEqual(["learner", "staff"]);
    expect(schema.properties["account"]).not.toHaveProperty("default");
  });
});
