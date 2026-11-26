import { readFileSync } from "node:fs";
import { parse } from "yaml";
import { describe, expect, it } from "vitest";
import { generatedFilePath, specFilePath } from "./files.ts";
import { describeDrift, generateTypes } from "./generate.ts";
import { checkHouseRules, type Contract } from "./house-rules.ts";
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
      expect(Object.keys(doc.paths), file).toEqual(["/health"]);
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
