import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { expect, test } from "@playwright/test";

import { operationKey, privateOperations, readContract } from "../src/access/contract";
import { MATRIX_FILE, checkAccessRows, isTaskCode } from "../src/access/guard";
import { ACCESS_ROWS } from "../src/access/matrix";
import { readApiTestTitles } from "../src/access/titles";

const FAKE_CONTRACT = `
openapi: 3.1.0
paths:
  /api/v1/content/tests/{test_id}:
    get:
      operationId: getTest
      security:
        - cookieAuth: []
  /api/v1/content/tests:
    get:
      operationId: listTests
      security:
        - cookieAuth: []
  /api/v1/content/public/{slug}:
    get:
      operationId: getPublic
      security: []
`;

function fakeContractFolder(): string {
  const folder = mkdtempSync(join(tmpdir(), "e2e-contract-"));
  writeFileSync(join(folder, "content.yaml"), FAKE_CONTRACT);
  return folder;
}

test("f01_r19_every_contract_operation_with_an_id_has_an_access_row", () => {
  const problems = checkAccessRows(readContract(), ACCESS_ROWS, readApiTestTitles());
  expect(problems).toEqual([]);
  expect(ACCESS_ROWS.map((row) => row.operation)).toContain(
    "DELETE /api/v1/me/devices/{device_id}",
  );
});

test("f01_r19_a_new_operation_without_a_row_fails_with_instructions", () => {
  const folder = fakeContractFolder();
  try {
    const problems = checkAccessRows(readContract(folder), ACCESS_ROWS);
    const text = problems.join("\n");
    expect(text).toContain("GET");
    expect(text).toContain("/api/v1/content/tests/{test_id}");
    expect(text).toContain(MATRIX_FILE);
    expect(MATRIX_FILE).toBe("tests/e2e/src/access/matrix.ts");
    expect(text).not.toContain("listTests");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("f01_r19_a_row_for_a_missing_operation_fails", () => {
  const rows = [...ACCESS_ROWS, { operation: "GET /api/v1/gone/{gone_id}", deferred: "T-1-27" }];
  const problems = checkAccessRows(readContract(), rows);
  expect(problems.join("\n")).toContain("GET /api/v1/gone/{gone_id}");
  expect(problems.join("\n")).toContain(MATRIX_FILE);
});

test("f01_r19_a_deferred_row_needs_a_task_code_that_exists", () => {
  expect(isTaskCode("T-1-27")).toBe(true);
  expect(isTaskCode("S-1-05")).toBe(true);
  expect(isTaskCode("T-9-99")).toBe(true);
  expect(isTaskCode("later")).toBe(false);
  expect(isTaskCode("")).toBe(false);
  expect(isTaskCode("t-1-27")).toBe(false);

  const folder = fakeContractFolder();
  try {
    const operations = readContract(folder);
    const withBadCode = checkAccessRows(operations, [
      { operation: "GET /api/v1/content/tests/{test_id}", deferred: "soon" },
      { operation: "GET /api/v1/content/public/{slug}", deferred: "T-1-27" },
    ]);
    expect(withBadCode.join("\n")).toContain("soon");
    const fine = checkAccessRows(operations, [
      { operation: "GET /api/v1/content/tests/{test_id}", deferred: "T-1-27" },
      { operation: "GET /api/v1/content/public/{slug}", deferred: "T-1-27" },
    ]);
    expect(fine).toEqual([]);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("f01_r19_a_row_must_name_a_test_that_exists", () => {
  const rows = [{ operation: "DELETE /api/v1/me/devices/{device_id}", test: "no_such_test" }];
  const problems = checkAccessRows(readContract(), rows, ["f10_r03_something_else"]);
  expect(problems.join("\n")).toContain("no_such_test");
});

test("f10_r03_contract_reader_lists_secured_operations_and_skips_public_ones", () => {
  const keys = privateOperations(readContract()).map(operationKey);
  expect(keys).toContain("GET /api/v1/me");
  expect(keys).toContain("DELETE /api/v1/me/devices/{device_id}");
  expect(keys).toContain("GET /api/v1/events");
  for (const left of [
    "POST /api/v1/auth/otp",
    "POST /api/v1/auth/otp/verify",
    "GET /api/v1/meta",
    "GET /health",
    "GET /ready",
  ]) {
    expect(keys).not.toContain(left);
  }
  expect(keys.some((key) => key.includes("/internal/"))).toBe(false);
  expect(readContract().some((operation) => operation.path.startsWith("/internal"))).toBe(false);
});
