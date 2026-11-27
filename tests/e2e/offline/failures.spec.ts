import { expect, test } from "@playwright/test";

import { AFTER_OWN_SUBMIT, describeFailure, isAllowedFailure, problemCode } from "../src/failures";

const LEASE_LOST = {
  status: 409,
  method: "POST",
  path: "/api/v1/attempts/a/heartbeat",
  code: "ATTEMPT_LEASE_LOST",
};

test("watcher_allows_a_status_whatever_the_code", () => {
  expect(isAllowedFailure(LEASE_LOST, [401, 409])).toBe(true);
});

test("watcher_allows_a_code_only_with_its_status", () => {
  expect(isAllowedFailure(LEASE_LOST, [{ status: 409, code: "ATTEMPT_LEASE_LOST" }])).toBe(true);
  expect(isAllowedFailure(LEASE_LOST, [{ status: 409, code: "EVENT_SEQ_CONFLICT" }])).toBe(false);
  expect(isAllowedFailure(LEASE_LOST, [{ status: 422, code: "ATTEMPT_LEASE_LOST" }])).toBe(false);
  expect(isAllowedFailure({ ...LEASE_LOST, code: undefined }, [{ status: 409, code: "" }])).toBe(
    false,
  );
});

test("watcher_reads_the_code_of_a_problem_body_only", () => {
  expect(problemCode('{"status":409,"code":"EVENT_SEQ_CONFLICT"}')).toBe("EVENT_SEQ_CONFLICT");
  expect(problemCode('{"status":409}')).toBeUndefined();
  expect(problemCode('{"code":7}')).toBeUndefined();
  expect(problemCode("<html>")).toBeUndefined();
  expect(problemCode("")).toBeUndefined();
});

test("watcher_names_the_call_and_the_code_of_a_failure", () => {
  expect(describeFailure(LEASE_LOST)).toBe(
    "response 409 POST /api/v1/attempts/a/heartbeat ATTEMPT_LEASE_LOST",
  );
  expect(describeFailure({ ...LEASE_LOST, code: undefined })).toBe(
    "response 409 POST /api/v1/attempts/a/heartbeat (no problem code)",
  );
});

test("watcher_allows_a_beat_that_crosses_the_own_submit_and_nothing_else", () => {
  const lateBeat = { ...LEASE_LOST, code: "ALREADY_SUBMITTED" };
  expect(isAllowedFailure(lateBeat, [401, AFTER_OWN_SUBMIT])).toBe(true);
  expect(isAllowedFailure(LEASE_LOST, [401, AFTER_OWN_SUBMIT])).toBe(false);
  expect(isAllowedFailure({ ...lateBeat, status: 422 }, [401, AFTER_OWN_SUBMIT])).toBe(false);
});
