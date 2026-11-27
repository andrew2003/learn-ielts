export interface RuleViolation {
  file: string;
  rule:
    | "path-prefix"
    | "idempotency-key"
    | "problem-json"
    | "uuid-path-parameter"
    | "operation-id"
    | "ms-integer";
  message: string;
}

export interface Contract {
  file: string;
  document: unknown;
}

type JsonObject = Record<string, unknown>;

const ALLOWED_PREFIXES = ["/api/v1/", "/api/v1/admin/", "/internal/v1/"];
const EXEMPT_PATHS = ["/health", "/ready"];
const WRITE_METHODS = ["post", "put", "patch", "delete"];
const METHODS = ["get", "head", "options", ...WRITE_METHODS, "trace"];
/** Writes that carry their own sequence number and are repeated on purpose, so they need no key. */
const IDEMPOTENCY_EXEMPT_WRITES = [
  "POST /api/v1/attempts/{attempt_id}/heartbeat",
  "POST /api/v1/attempts/{attempt_id}/events",
];
const IDEMPOTENCY_REF = "#/components/parameters/IdempotencyKey";
const PROBLEM_JSON = "application/problem+json";
const CAMEL_CASE = /^[a-z][a-zA-Z0-9]*$/;

function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function objectAt(value: unknown, key: string): JsonObject {
  const found = isObject(value) ? value[key] : undefined;
  return isObject(found) ? found : {};
}

/** Follows a local `$ref` such as `#/components/parameters/Name`; other values are returned as they are. */
function resolve(document: unknown, value: unknown): unknown {
  if (!isObject(value) || typeof value["$ref"] !== "string") {
    return value;
  }
  let current: unknown = document;
  for (const part of value["$ref"].replace(/^#\//, "").split("/")) {
    current = isObject(current) ? current[part] : undefined;
  }
  return current;
}

function operationsOf(
  document: unknown,
): { path: string; method: string; operation: JsonObject; pathItem: JsonObject }[] {
  const found = [];
  for (const [path, pathItem] of Object.entries(objectAt(document, "paths"))) {
    if (!isObject(pathItem)) {
      continue;
    }
    for (const method of METHODS) {
      const operation = pathItem[method];
      if (isObject(operation)) {
        found.push({ path, method, operation, pathItem });
      }
    }
  }
  return found;
}

function parametersOf(document: unknown, ...owners: JsonObject[]): JsonObject[] {
  const resolved: JsonObject[] = [];
  for (const owner of owners) {
    const list = owner["parameters"];
    if (!Array.isArray(list)) {
      continue;
    }
    for (const entry of list as unknown[]) {
      const parameter = resolve(document, entry);
      if (isObject(parameter)) {
        resolved.push(parameter);
      }
    }
  }
  return resolved;
}

function hasIdempotencyKey(owners: JsonObject[]): boolean {
  return owners.some((owner) => {
    const list = owner["parameters"];
    return (
      Array.isArray(list) &&
      (list as unknown[]).some((entry) => isObject(entry) && entry["$ref"] === IDEMPOTENCY_REF)
    );
  });
}

const MS_SUFFIX = /_ms$/;
const EXAMPLE_KEYS = ["example", "examples", "default", "enum", "const"];

/** Walks every schema of the document and reports a `*_ms` property that is not a whole number of at least 0. */
function msViolations(document: unknown): string[] {
  const found: string[] = [];
  const walk = (node: unknown, where: string): void => {
    if (Array.isArray(node)) {
      (node as unknown[]).forEach((item, index) => {
        walk(item, `${where}/${String(index)}`);
      });
      return;
    }
    if (!isObject(node)) {
      return;
    }
    for (const [key, value] of Object.entries(node)) {
      if (EXAMPLE_KEYS.includes(key)) {
        continue;
      }
      if (key === "properties" && isObject(value)) {
        for (const [name, spec] of Object.entries(value)) {
          if (!MS_SUFFIX.test(name)) {
            continue;
          }
          const schema = resolve(document, spec);
          const minimum = isObject(schema) ? schema["minimum"] : undefined;
          const isWholeNumber = isObject(schema) && schema["type"] === "integer";
          if (!isWholeNumber || typeof minimum !== "number" || minimum < 0) {
            found.push(
              `${where}/properties/${name}: a time in milliseconds must be type: integer with a minimum of 0 or more`,
            );
          }
        }
      }
      walk(value, `${where}/${key}`);
    }
  };
  walk(document, "#");
  return found;
}

export function checkHouseRules(contracts: readonly Contract[]): RuleViolation[] {
  const violations: RuleViolation[] = [];
  const operationIds = new Map<string, string>();
  for (const { file, document } of contracts) {
    const add = (rule: RuleViolation["rule"], message: string): void => {
      violations.push({ file, rule, message });
    };
    for (const message of msViolations(document)) {
      add("ms-integer", message);
    }
    for (const { path, method, operation, pathItem } of operationsOf(document)) {
      const label = `${method.toUpperCase()} ${path}`;
      if (
        !EXEMPT_PATHS.includes(path) &&
        !ALLOWED_PREFIXES.some((prefix) => path.startsWith(prefix))
      ) {
        add(
          "path-prefix",
          `${label}: a path must start with /api/v1/, /api/v1/admin/ or /internal/v1/ (only /health and /ready are exempt)`,
        );
      }
      if (
        WRITE_METHODS.includes(method) &&
        !IDEMPOTENCY_EXEMPT_WRITES.includes(label) &&
        !hasIdempotencyKey([pathItem, operation])
      ) {
        add("idempotency-key", `${label}: a write must reference ${IDEMPOTENCY_REF}`);
      }
      for (const [status, response] of Object.entries(objectAt(operation, "responses"))) {
        if (!/^[45]/.test(status)) {
          continue;
        }
        const content = objectAt(resolve(document, response), "content");
        if (!(PROBLEM_JSON in content) || Object.keys(content).length !== 1) {
          add("problem-json", `${label}: the ${status} response must use only ${PROBLEM_JSON}`);
        }
      }
      for (const parameter of parametersOf(document, pathItem, operation)) {
        const name = parameter["name"];
        if (parameter["in"] === "path" && typeof name === "string" && name.endsWith("_id")) {
          const schema = resolve(document, parameter["schema"]);
          if (!isObject(schema) || schema["format"] !== "uuid") {
            add("uuid-path-parameter", `${label}: path parameter ${name} must have format: uuid`);
          }
        }
      }
      const operationId = operation["operationId"];
      if (typeof operationId !== "string" || !CAMEL_CASE.test(operationId)) {
        add("operation-id", `${label}: operationId must be camelCase`);
      } else if (operationIds.has(operationId)) {
        add(
          "operation-id",
          `${label}: operationId ${operationId} is already used in ${operationIds.get(operationId) ?? "another file"}`,
        );
      } else {
        operationIds.set(operationId, file);
      }
    }
  }
  return violations;
}
