import { beforeEach, expect, test } from "vitest";

import { ApiError, NetworkError } from "../../../api/errors";
import type { SaveDictationRequest } from "../../../api/learning";
import { MAX_QUEUED, enqueue, flushQueue, readQueue } from "./queue";

const USER = "u1";
const body = (n: number): SaveDictationRequest => ({
  op_id: `0192e1b4-2a6d-7c80-8f44-${String(n).padStart(12, "0")}`,
  section_id: "s",
  sentence_id: "t",
  level: "words",
  input: "x",
  score: { total: 1, correct: 1, missing: 0, extra: 0, misspelled: 0, wrong_form: 0, ratio: 1 },
  hints_used: 0,
  duration_ms: 1000,
});

beforeEach(() => {
  localStorage.clear();
});

test("f03_r21_save_dictation_once_and_offline_queue_keeps_at_most_fifty_and_drops_the_oldest", () => {
  for (let n = 0; n < MAX_QUEUED + 5; n += 1) {
    enqueue(localStorage, USER, { key: `k${String(n)}`, body: body(n) });
  }
  const items = readQueue(localStorage, USER);
  expect(items).toHaveLength(MAX_QUEUED);
  expect(items[0]?.body.op_id).toBe(body(5).op_id);
});

test("f03_r21_save_dictation_once_and_offline_queue_same_op_id_is_kept_once", () => {
  enqueue(localStorage, USER, { key: "k", body: body(1) });
  enqueue(localStorage, USER, { key: "k", body: body(1) });
  expect(readQueue(localStorage, USER)).toHaveLength(1);
});

test("f03_r21_save_dictation_once_and_offline_queue_flush_sends_with_the_same_key_then_empties", async () => {
  enqueue(localStorage, USER, { key: "k1", body: body(1) });
  enqueue(localStorage, USER, { key: "k2", body: body(2) });
  const sent: string[] = [];
  const count = await flushQueue(localStorage, USER, (item, key) => {
    sent.push(`${item.op_id}:${key}`);
    return Promise.resolve();
  });
  expect(count).toBe(2);
  expect(sent).toEqual([`${body(1).op_id}:k1`, `${body(2).op_id}:k2`]);
  expect(readQueue(localStorage, USER)).toEqual([]);
  expect(await flushQueue(localStorage, USER, () => Promise.reject(new Error("never")))).toBe(0);
});

test("f03_r21_save_dictation_once_and_offline_queue_a_network_failure_keeps_the_rest_and_a_refusal_drops_one", async () => {
  enqueue(localStorage, USER, { key: "k1", body: body(1) });
  enqueue(localStorage, USER, { key: "k2", body: body(2) });
  await flushQueue(localStorage, USER, () => Promise.reject(new NetworkError()));
  expect(readQueue(localStorage, USER)).toHaveLength(2);
  const refuse = () => Promise.reject(new ApiError({ status: 404, code: "NOT_FOUND" }));
  await flushQueue(localStorage, USER, refuse);
  expect(readQueue(localStorage, USER)).toEqual([]);
});

test("f03_r21_save_dictation_once_and_offline_queue_is_kept_per_user", async () => {
  enqueue(localStorage, "u1", { key: "k1", body: body(1) });
  enqueue(localStorage, "u2", { key: "k2", body: body(2) });
  const sent: string[] = [];
  await flushQueue(localStorage, "u2", (item) => {
    sent.push(item.op_id);
    return Promise.resolve();
  });
  expect(sent).toEqual([body(2).op_id]);
  expect(readQueue(localStorage, "u1")).toHaveLength(1);
  expect(readQueue(localStorage, "u2")).toEqual([]);
});

test("f03_r21_save_dictation_once_and_offline_queue_keeps_work_when_the_login_lapsed", async () => {
  enqueue(localStorage, USER, { key: "k1", body: body(1) });
  for (const status of [401, 403]) {
    await flushQueue(localStorage, USER, () =>
      Promise.reject(new ApiError({ status, code: "UNAUTHENTICATED" })),
    );
    expect(readQueue(localStorage, USER)).toHaveLength(1);
  }
});
