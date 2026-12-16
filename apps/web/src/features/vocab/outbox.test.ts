import { beforeEach, describe, expect, test, vi } from "vitest";

import { ApiError, NetworkError } from "../../api/errors";
import type { ReviewOp, SyncReviewsResult } from "../../api/vocabulary";
import { cardId } from "../../test/fake-vocabulary";
import {
  appendReview,
  flushOutbox,
  outboxIsVolatile,
  outboxNotices,
  queuedMemories,
  readOutbox,
  resetOutbox,
} from "./outbox";

const USER = "user-a";
const review = (n: number): ReviewOp => ({
  op_id: `op-${String(n)}`,
  card_id: cardId(n),
  memory: "read",
  game: "flashcard",
  rating: "good",
  elapsed_ms: 1000,
  reviewed_at: "2026-12-17T01:00:00Z",
});
const undo = (n: number, target: number): ReviewOp => ({
  op_id: `op-${String(n)}`,
  undo_op_id: `op-${String(target)}`,
  reviewed_at: "2026-12-17T01:00:01Z",
});
const ids = () => readOutbox(USER).map((op) => op.op_id);
const answer = (part: Partial<SyncReviewsResult>): SyncReviewsResult => ({
  applied: [],
  duplicates: [],
  rejected: [],
  states: [],
  ...part,
});
const applyAll = (items: ReviewOp[]) =>
  Promise.resolve(answer({ applied: items.map((item) => item.op_id) }));
const yes = () => true;

beforeEach(() => {
  resetOutbox();
});

describe("f13_r01_the_outbox_keeps_what_the_server_may_take_later", () => {
  test("mixed answers remove what is settled and keep the future one", async () => {
    for (const n of [1, 2, 3, 4]) {
      appendReview(USER, review(n));
    }
    appendReview(USER, undo(5, 3));
    let calls = 0;
    await flushOutbox(
      USER,
      () => {
        calls += 1;
        return Promise.resolve(
          calls > 1
            ? answer({
                rejected: [
                  { op_id: "op-3", code: "FUTURE_TIME" },
                  { op_id: "op-5", code: "UNKNOWN_OP" },
                ],
              })
            : answer({
                applied: ["op-1"],
                duplicates: ["op-2"],
                rejected: [
                  { op_id: "op-3", code: "FUTURE_TIME" },
                  { op_id: "op-4", code: "UNKNOWN_CARD" },
                  { op_id: "op-5", code: "UNKNOWN_OP" },
                ],
              }),
        );
      },
      yes,
    );
    expect(ids()).toEqual(["op-3", "op-5"]);
    expect(outboxNotices(USER)).toEqual({ lost: 1, clock: true });
  });

  test("a refused batch is sent one by one and only the bad item is dropped", async () => {
    for (const n of [1, 2, 3]) {
      appendReview(USER, review(n));
    }
    const sent: string[][] = [];
    await flushOutbox(
      USER,
      (items) => {
        sent.push(items.map((item) => item.op_id));
        if (items.length > 1 || items[0]?.op_id === "op-2") {
          return Promise.reject(new ApiError({ status: 422, code: "VALIDATION_FAILED" }));
        }
        return applyAll(items);
      },
      yes,
    );
    expect(sent).toEqual([["op-1", "op-2", "op-3"], ["op-1"], ["op-2"], ["op-3"]]);
    expect(ids()).toEqual([]);
    expect(outboxNotices(USER).lost).toBe(1);
  });

  test("501 items go as two batches", async () => {
    for (let n = 1; n <= 501; n += 1) {
      appendReview(USER, review(n));
    }
    const sizes: number[] = [];
    await flushOutbox(
      USER,
      (items) => {
        sizes.push(items.length);
        return applyAll(items);
      },
      yes,
    );
    expect(sizes).toEqual([500, 1]);
    expect(ids()).toEqual([]);
  });

  test.each<[string, Error]>([
    ["network", new NetworkError()],
    ["401", new ApiError({ status: 401, code: "UNAUTHENTICATED" })],
    ["403", new ApiError({ status: 403, code: "FORBIDDEN" })],
    ["404", new ApiError({ status: 404, code: "NOT_FOUND" })],
    ["429", new ApiError({ status: 429, code: "RATE_LIMITED" })],
    ["500", new ApiError({ status: 500, code: "INTERNAL" })],
  ])("%s keeps everything", async (_name, error) => {
    appendReview(USER, review(1));
    await flushOutbox(USER, () => Promise.reject(error), yes);
    expect(ids()).toEqual(["op-1"]);
    expect(outboxNotices(USER)).toEqual({ lost: 0, clock: false });
  });

  test("the same body keeps its key while the outcome is unknown", async () => {
    appendReview(USER, review(1));
    const keys: string[] = [];
    for (const error of [new NetworkError(), new NetworkError()]) {
      await flushOutbox(
        USER,
        (_items, key) => {
          keys.push(key);
          return Promise.reject(error);
        },
        yes,
      );
    }
    expect(keys[0]).toBe(keys[1]);
  });

  test("nothing is sent once somebody else is signed in", async () => {
    appendReview(USER, review(1));
    let calls = 0;
    await flushOutbox(
      USER,
      (items) => {
        calls += 1;
        return applyAll(items);
      },
      () => false,
    );
    expect(calls).toBe(0);
    expect(ids()).toEqual(["op-1"]);
  });

  test("an undone review no longer hides its card", () => {
    appendReview(USER, review(1));
    appendReview(USER, review(2));
    appendReview(USER, undo(3, 1));
    expect([...queuedMemories(USER)]).toEqual([`${cardId(2)}:read`]);
  });

  test("a full device keeps the reviews in memory and says so", () => {
    const spy = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
      throw new Error("full");
    });
    try {
      appendReview(USER, review(1));
      expect(ids()).toEqual(["op-1"]);
      expect(outboxIsVolatile(USER)).toBe(true);
    } finally {
      spy.mockRestore();
    }
  });
});
