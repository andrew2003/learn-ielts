import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import "../../../test/idb";
import { createApiClient } from "../../../api/client";
import { DEFAULT_ME, FakeGateway } from "../../../test/fake-gateway";
import { ATTEMPT_ID, questionId } from "../../../test/fake-practice";
import { pending, readAnswers, setAnswer, unsentCountOf } from "../store/answers";
import { Outbox, syncUnsent } from "./outbox";
import type { OutboxHost, OutboxStatus } from "./outbox";

const realSetTimeout = globalThis.setTimeout;
const USER = DEFAULT_ME.id;
const rigs: Outbox[] = [];

/** The fake IndexedDB works on real timers: give it real time to finish. */
async function until(check: () => boolean): Promise<void> {
  for (let i = 0; i < 200 && !check(); i += 1) {
    await new Promise((resolve) => realSetTimeout(resolve, 5));
  }
}
const ENDPOINT = `PATCH /api/v1/attempts/${ATTEMPT_ID}/responses`;

interface Rig {
  gateway: FakeGateway;
  outbox: Outbox;
  token: { current: string | null };
  seen: {
    lost: number;
    closed: number;
    adopted: string[][];
    dropped: number[];
    fixable: string[];
    status: OutboxStatus[];
  };
  api: ReturnType<typeof createApiClient>;
  offsetMs: { current: number };
}

function rig(state: "listening" | "sound_check" = "listening"): Rig {
  const gateway = new FakeGateway({ signedIn: true });
  const record = gateway.practice.seed({ owner: USER, state, token: "tok-1" });
  const api = createApiClient({
    fetch: gateway.fetch,
    baseUrl: "http://gateway.test",
    appVersion: "test",
    onSessionLost: () => undefined,
  });
  const token = { current: record.token as string | null };
  const offsetMs = { current: 0 };
  const seen: Rig["seen"] = {
    lost: 0,
    closed: 0,
    adopted: [],
    dropped: [],
    fixable: [],
    status: [],
  };
  const host: OutboxHost = {
    api,
    userId: USER,
    attemptId: ATTEMPT_ID,
    token: () => token.current,
    clientNow: () => Date.now() + offsetMs.current,
    resyncClock: async () => {
      const status = await api.getAttempt(ATTEMPT_ID);
      offsetMs.current = Date.parse(status.server_time) - Date.now();
      return Date.now() + offsetMs.current;
    },
    onLeaseLost: () => {
      seen.lost += 1;
    },
    onClosed: () => {
      seen.closed += 1;
    },
    onAdopted: (ids) => seen.adopted.push(ids),
    onDropped: (n) => seen.dropped.push(n),
    onFixable: (code) => seen.fixable.push(code),
    onStatus: (s) => seen.status.push(s),
  };
  const outbox = new Outbox(host);
  rigs.push(outbox);
  return { gateway, outbox, token, seen, api, offsetMs };
}

const type = (q: number, value: string | null, at = new Date()) =>
  setAnswer(USER, ATTEMPT_ID, questionId(q), value, at.toISOString());

describe("outbox", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    vi.setSystemTime(new Date("2026-11-27T10:00:00Z"));
  });
  afterEach(async () => {
    for (const outbox of rigs.splice(0)) {
      outbox.stop();
      await outbox.idle();
    }
    vi.useRealTimers();
  });

  test("f13_r01_same_answer_is_sent_once_however_often_the_flush_runs", async () => {
    const r = rig();
    await type(1, "cat");
    r.gateway.script(ENDPOINT, "reply_lost");
    await Promise.all([r.outbox.flush(), r.outbox.flush(), r.outbox.flush()]);
    expect(await unsentCountOf(USER, ATTEMPT_ID)).toBe(1);
    await vi.advanceTimersByTimeAsync(2000);
    await until(() => r.gateway.practice.attempt().stored.length === 1);
    await r.outbox.idle();
    expect(r.gateway.practice.attempt().stored).toHaveLength(1);
    expect(await pending(USER, ATTEMPT_ID)).toEqual([]);
    await r.outbox.flush();
    await r.outbox.flush();
    expect(r.gateway.practice.attempt().stored).toHaveLength(1);
    expect(r.gateway.practice.valueOf(questionId(1))).toBe("cat");
  });

  test("f13_r01_lost_reply_is_retried_with_the_same_op_id", async () => {
    const r = rig();
    await type(1, "cat");
    r.gateway.script(ENDPOINT, "reply_lost");
    await r.outbox.flush();
    const first = r.gateway.calls.filter(
      (c) => `${c.method} ${c.path}` === `PATCH /api/v1/attempts/${ATTEMPT_ID}/responses`,
    );
    expect(first).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1300);
    await until(() => r.gateway.calls.filter((c) => c.method === "PATCH").length >= 2);
    const all = r.gateway.calls.filter((c) => c.method === "PATCH");
    expect(all).toHaveLength(2);
    const ids = all.map((c) => (c.body as { ops: { op_id: string }[] }).ops[0]?.op_id);
    expect(ids[0]).toBeDefined();
    expect(ids[0]).toBe(ids[1]);
    expect(r.gateway.practice.attempt().stored).toHaveLength(1);
    expect(await unsentCountOf(USER, ATTEMPT_ID)).toBe(0);
  });

  test("a room that is detached and attached again keeps sending", async () => {
    const r = rig();
    await type(1, "cat");
    r.outbox.detach();
    await r.outbox.flush();
    expect(r.gateway.practice.attempt().stored).toHaveLength(0);
    r.outbox.attach();
    await r.outbox.flush();
    expect(r.gateway.practice.attempt().stored).toHaveLength(1);
  });

  test("a room that leaves the screen during a send hears no status", async () => {
    const r = rig();
    await type(1, "cat");
    const sending = r.outbox.flush();
    r.outbox.detach();
    await sending;
    expect(r.gateway.practice.attempt().stored).toHaveLength(1);
    expect(r.seen.status).toEqual([]);
    await r.outbox.report();
    expect(r.seen.status).toEqual([]);
  });

  test("a failing network retries with growing waits and sends once when it returns", async () => {
    const r = rig();
    await type(1, "cat");
    r.gateway.offline = true;
    await r.outbox.flush();
    for (const wait of [1100, 2200, 4400]) {
      await vi.advanceTimersByTimeAsync(wait);
    }
    expect(r.seen.status.at(-1)?.failing).toBe(true);
    expect(r.gateway.practice.attempt().stored).toHaveLength(0);
    r.gateway.offline = false;
    await r.outbox.retryNow();
    expect(r.gateway.practice.attempt().stored).toHaveLength(1);
    expect(r.seen.status.at(-1)).toEqual({ pending: 0, failing: false });
  });

  test("a server error waits for Retry-After", async () => {
    const r = rig();
    await type(1, "cat");
    r.gateway.script(ENDPOINT, { status: 429, code: "RATE_LIMITED", retryAfter: 20 });
    await r.outbox.flush();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(r.gateway.practice.attempt().stored).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(11_000);
    await until(() => r.gateway.practice.attempt().stored.length === 1);
    expect(r.gateway.practice.attempt().stored).toHaveLength(1);
  });

  test("the first send is 800 ms after the first change", async () => {
    const r = rig();
    await type(1, "cat");
    await r.outbox.noted();
    await vi.advanceTimersByTimeAsync(700);
    expect(r.gateway.practice.attempt().stored).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(200);
    await until(() => r.gateway.practice.attempt().stored.length === 1);
    expect(r.gateway.practice.attempt().stored).toHaveLength(1);
  });

  test("f02_r10_lease_lost_stops_sending_and_keeps_the_answers", async () => {
    const r = rig();
    r.gateway.practice.claimElsewhere();
    await type(1, "one");
    await type(2, "two");
    await r.outbox.flush();
    expect(r.seen.lost).toBe(1);
    expect(r.gateway.practice.attempt().stored).toHaveLength(0);
    expect(await unsentCountOf(USER, ATTEMPT_ID)).toBe(2);
    const calls = r.gateway.calls.length;
    await r.outbox.flush();
    expect(r.gateway.calls.length).toBe(calls);
    const out = await syncUnsent(r.api, USER, ATTEMPT_ID);
    expect(out.status).toBe("ok");
    const sync = r.gateway.calls.find((c) => c.path === "/api/v1/sync/attempts");
    const body = sync?.body as { items: { attempt_id: string; ops: { question_id: string }[] }[] };
    expect(body.items).toHaveLength(1);
    expect(body.items[0]?.ops.map((o) => o.question_id).sort()).toEqual(
      [questionId(1), questionId(2)].sort(),
    );
    expect(JSON.stringify(sync?.body)).not.toContain("tok-1");
    expect(await unsentCountOf(USER, ATTEMPT_ID)).toBe(0);
    expect(r.gateway.practice.valueOf(questionId(2))).toBe("two");
  });

  test("f02_r10_already_submitted_closes_the_room", async () => {
    const r = rig();
    r.gateway.practice.setState("submitted");
    await type(1, "late");
    await r.outbox.flush();
    expect(r.seen.closed).toBe(1);
    const calls = r.gateway.calls.length;
    await r.outbox.flush();
    await type(2, "later");
    await r.outbox.flush();
    expect(r.gateway.calls.length).toBe(calls);
    expect(r.gateway.practice.attempt().aside).toHaveLength(1);
  });

  test("f13_r01_stale_reply_changes_the_shown_value_and_says_so", async () => {
    const r = rig();
    r.gateway.practice.serverSet(questionId(1), "from B", 50);
    await type(1, "mine");
    await r.outbox.flush();
    // the local op got a low seq (1) against the server's 50
    expect((await readAnswers(USER, ATTEMPT_ID))[questionId(1)]).toBe("from B");
    expect(r.seen.adopted).toEqual([[questionId(1)]]);
    expect(await unsentCountOf(USER, ATTEMPT_ID)).toBe(0);
  });

  test("f13_r01_future_timestamp_is_never_sent_with_a_wrong_device_clock", async () => {
    const r = rig();
    const serverBase = Date.parse("2026-11-27T10:00:00Z");
    r.gateway.practice.serverNow = () => serverBase;
    vi.setSystemTime(new Date(serverBase + 2 * 3600_000));
    await type(1, "cat", new Date()); // typed with an uncorrected clock: two hours ahead
    await r.outbox.flush();
    expect(r.gateway.practice.valueOf(questionId(1))).toBe("cat");
    const stored = r.gateway.practice.attempt().stored[0];
    expect(Date.parse(stored?.client_ts ?? "")).toBeLessThanOrEqual(serverBase + 5000);
    expect(await unsentCountOf(USER, ATTEMPT_ID)).toBe(0);
  });

  test("unknown questions are dropped and counted, never retried", async () => {
    const r = rig();
    await setAnswer(
      USER,
      ATTEMPT_ID,
      "0192f9a0-0000-7000-8000-00000000dead",
      "x",
      new Date().toISOString(),
    );
    await r.outbox.flush();
    expect(r.seen.dropped).toEqual([1]);
    expect(await unsentCountOf(USER, ATTEMPT_ID)).toBe(0);
  });

  test("f02_r12_empty_answer_is_sent_as_null_at_the_outbox", async () => {
    const r = rig();
    await type(1, "cat");
    await r.outbox.flush();
    await type(1, null);
    await r.outbox.flush();
    expect(r.gateway.practice.valueOf(questionId(1))).toBeNull();
    const last = r.gateway.practice.attempt().stored.at(-1);
    expect(last?.value).toBeNull();
  });

  test("a different 4xx is shown once and the answer stays", async () => {
    const r = rig();
    await type(1, "cat");
    r.gateway.script(ENDPOINT, { status: 422, code: "VALIDATION_FAILED" });
    await r.outbox.flush();
    expect(r.seen.fixable).toEqual(["VALIDATION_FAILED"]);
    expect(await unsentCountOf(USER, ATTEMPT_ID)).toBe(1);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(r.gateway.calls.filter((c) => c.method === "PATCH")).toHaveLength(1);
  });

  test("more than 100 operations go in batches", async () => {
    const r = rig();
    const questions = Array.from({ length: 130 }, (_, i) => i + 1);
    r.gateway.practice.attempt().questions.push(
      ...questions.slice(40).map((n) => ({
        id: questionId(n),
        number: n,
        part: 4,
        question_type: "short_answer",
        prompt: "x",
      })),
    );
    for (const n of questions) {
      await type(n, `v${String(n)}`);
    }
    await r.outbox.flush();
    const sizes = r.gateway.calls
      .filter((c) => c.method === "PATCH")
      .map((c) => (c.body as { ops: unknown[] }).ops.length);
    expect(sizes).toEqual([100, 30]);
  });
});
