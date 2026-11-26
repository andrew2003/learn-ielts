import { readFileSync } from "node:fs";
import { parse } from "yaml";
import { describe, expect, expectTypeOf, it } from "vitest";
import { generatedFilePath, specFilePath } from "./files.ts";
import { describeDrift, generateTypes } from "./generate.ts";
import { checkHouseRules, type Contract } from "./house-rules.ts";
import { createGatewayClient, type AppPaths } from "./index.ts";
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
      if (!["identity.yaml", "gateway.yaml"].includes(file)) {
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
        "GET /internal/v1/jwks",
        "GET /internal/v1/sessions/revoked",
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
