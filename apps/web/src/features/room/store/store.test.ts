import { describe, expect, test, vi } from "vitest";

import "../../../test/idb";
import {
  applyServer,
  makeOps,
  markSent,
  pending,
  readAnswers,
  setAnswer,
  unsentCount,
} from "./answers";
import { isDegraded, roomDb } from "./db";
import { readMeta, raiseSeq, takeSeq } from "./meta";
import { purgeUser } from "./purge";
import { readLease, writeLease } from "./lease";

const A = "0192f3c0-0000-7000-8000-00000000000a";
const B = "0192f3c0-0000-7000-8000-00000000000b";
const ATTEMPT = "0192f3c0-0000-7000-8000-0000000000a1";
const OTHER = "0192f3c0-0000-7000-8000-0000000000a2";
const Q = (n: number) => `0192f3c0-0000-7000-8000-0000000001${String(n).padStart(2, "0")}`;
const TS = "2026-11-27T10:00:00Z";

describe("answer store", () => {
  test("f13_r05_user_b_never_sees_user_a_local_answers", async () => {
    await setAnswer(A, ATTEMPT, Q(1), "cat", TS);
    await makeOps(A, ATTEMPT);
    await setAnswer(A, ATTEMPT, Q(2), "dog", TS);
    expect(await readAnswers(B, ATTEMPT)).toEqual({});
    expect(await pending(B, ATTEMPT)).toEqual([]);
    expect(await unsentCount(B)).toBe(0);
    await setAnswer(B, OTHER, Q(1), "bird", TS);
    const everything = await Promise.all([
      roomDb.list("ops", `a|${B}|`),
      roomDb.list("ops", `o|${B}|`),
    ]);
    expect(JSON.stringify(everything)).not.toContain("cat");
    expect(JSON.stringify(everything)).not.toContain("dog");
    expect(await unsentCount(A)).toBe(2);
    await purgeUser(A);
    expect(await readAnswers(A, ATTEMPT)).toEqual({});
    expect(await pending(A, ATTEMPT)).toEqual([]);
    expect((await readMeta(A, ATTEMPT)).nextSeq).toBe(1);
    expect(await readAnswers(B, OTHER)).toEqual({ [Q(1)]: "bird" });
  });

  test("f13_r01_seq_counter_is_atomic_across_two_tabs", async () => {
    const work = async (offset: number) => {
      const seqs: number[] = [];
      await Promise.all(
        Array.from({ length: 50 }, async (_, i) => {
          seqs.push(await takeSeq(A, ATTEMPT));
          await setAnswer(A, ATTEMPT, Q(offset + i), `v${String(i)}`, TS);
        }),
      );
      return seqs;
    };
    const [one, two] = await Promise.all([work(0), work(50)]);
    const all = [...one, ...two];
    expect(new Set(all).size).toBe(100);
    expect(Math.min(...all)).toBe(1);
    const ops = await makeOps(A, ATTEMPT);
    expect(new Set(ops.map((op) => op.seq)).size).toBe(100);
    expect(Math.min(...ops.map((op) => op.seq))).toBeGreaterThan(100);
  });

  test("a claim raises the counter above the server version", async () => {
    await raiseSeq(A, ATTEMPT, 41);
    expect(await takeSeq(A, ATTEMPT)).toBe(42);
    await raiseSeq(A, ATTEMPT, 10);
    expect(await takeSeq(A, ATTEMPT)).toBe(43);
  });

  test("one question makes one operation per change and a sent one never returns", async () => {
    await setAnswer(A, ATTEMPT, Q(1), "a", TS);
    await setAnswer(A, ATTEMPT, Q(1), "ab", TS);
    const first = await makeOps(A, ATTEMPT);
    expect(first).toHaveLength(1);
    expect(first[0]?.value).toBe("ab");
    expect(await makeOps(A, ATTEMPT)).toEqual([]);
    expect(await pending(A, ATTEMPT)).toHaveLength(1);
    await markSent(A, ATTEMPT, [first[0]?.op_id ?? ""]);
    expect(await pending(A, ATTEMPT)).toEqual([]);
    expect(await unsentCount(A)).toBe(0);
    await setAnswer(A, ATTEMPT, Q(1), null, TS);
    expect((await makeOps(A, ATTEMPT))[0]?.value).toBeNull();
  });

  test("server values do not overwrite unsent edits unless their seq is higher", async () => {
    await setAnswer(A, ATTEMPT, Q(1), "mine", TS);
    await makeOps(A, ATTEMPT);
    const mine = (await pending(A, ATTEMPT))[0];
    expect(await applyServer(A, ATTEMPT, [{ question_id: Q(1), value: "theirs", seq: 0 }])).toEqual(
      [],
    );
    expect((await readAnswers(A, ATTEMPT))[Q(1)]).toBe("mine");
    const higher = (mine?.seq ?? 0) + 5;
    expect(
      await applyServer(A, ATTEMPT, [{ question_id: Q(1), value: "theirs", seq: higher }]),
    ).toEqual([Q(1)]);
    expect((await readAnswers(A, ATTEMPT))[Q(1)]).toBe("theirs");
  });

  test("f13_r05_room_works_without_indexeddb", async () => {
    vi.stubGlobal("indexedDB", {
      open: () => {
        throw new Error("blocked");
      },
    });
    try {
      await setAnswer(A, ATTEMPT, Q(1), "kept", TS);
      expect(isDegraded()).toBe(true);
      expect(await readAnswers(A, ATTEMPT)).toEqual({ [Q(1)]: "kept" });
      const ops = await makeOps(A, ATTEMPT);
      expect(ops).toHaveLength(1);
      expect(await pending(A, ATTEMPT)).toEqual(ops);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  test("the lease token lives in sessionStorage only", () => {
    writeLease(A, ATTEMPT, "token-1");
    expect(readLease(A, ATTEMPT)).toBe("token-1");
    expect(readLease(B, ATTEMPT)).toBeNull();
    expect(JSON.stringify(localStorage)).not.toContain("token-1");
  });
});
