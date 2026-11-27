import { createHash } from "node:crypto";
import { beforeEach, expect, test, vi } from "vitest";

import { RESUME_KEY } from "./resume-store";
import { sha256OfFile } from "./sha256";
import { fileOf, harness } from "../../../test/upload-harness";

const MIB = 1024 * 1024;

beforeEach(() => {
  localStorage.clear();
});

test("t1_43_sha256_streaming_matches_known_vector", async () => {
  const file = fileOf("big.bin", 10 * MIB);
  const expected = createHash("sha256")
    .update(new Uint8Array(await file.arrayBuffer()))
    .digest("hex");
  const progress: number[] = [];
  expect(
    await sha256OfFile(file, {
      onProgress: (done) => {
        progress.push(done);
      },
    }),
  ).toBe(expected);
  expect(progress).toEqual([4 * MIB, 8 * MIB, 10 * MIB]);

  const control = new AbortController();
  await expect(
    sha256OfFile(file, {
      signal: control.signal,
      onProgress: (done) => {
        if (done >= 4 * MIB) {
          control.abort();
        }
      },
    }),
  ).rejects.toMatchObject({ name: "AbortError" });
});

test("f01_r02_upload_parts_in_order_with_etags_and_join", async () => {
  const h = harness();
  const upload = h.uploader(fileOf("book.pdf", 20 * MIB));
  await upload.run();
  expect(upload.snapshot.phase).toBe("done");
  const parts = h.gateway.content.bucket.received;
  expect(parts.map((part) => part.n).sort()).toEqual([1, 2, 3]);
  const join = h.gateway.calls.find((call) => call.path.endsWith("/complete"));
  expect(join?.body).toEqual({
    etags: [
      { n: 1, etag: `etag-1-${String(8 * MIB)}` },
      { n: 2, etag: `etag-2-${String(8 * MIB)}` },
      { n: 3, etag: `etag-3-${String(4 * MIB)}` },
    ],
  });
  expect(h.gateway.keys).toHaveLength(2);
  expect(localStorage.getItem(RESUME_KEY)).toBe("{}");
});

test("f01_r02_network_drop_at_60_percent_resumes_without_restart", async () => {
  const h = harness();
  const bucket = h.gateway.content.bucket;
  bucket.dropOnce(2, Math.round(8 * MIB * 0.6));
  bucket.onPut = (part) => {
    if (part.n === 2 && bucket.countOf(2) === 0) {
      h.network.goOffline();
    }
  };
  const upload = h.uploader(fileOf("book.pdf", 20 * MIB));
  const running = upload.run();
  await vi.waitFor(() => {
    expect(upload.snapshot.phase).toBe("waiting_network");
  });
  expect(h.waits).toEqual([]);
  h.network.goOnline();
  await running;
  expect(upload.snapshot.phase).toBe("done");
  expect(bucket.countOf(1)).toBe(1);
  expect(bucket.countOf(2)).toBe(1);
  expect(bucket.countOf(3)).toBe(1);
  expect(h.gateway.content.calls.filter((call) => call === "createUpload")).toHaveLength(1);
});

test("f01_r02_reload_resumes_from_stored_etags", async () => {
  const h = harness();
  const bucket = h.gateway.content.bucket;
  const file = fileOf("book.pdf", 20 * MIB);
  bucket.answerOnce(3, 400);
  h.deps.partConcurrency = 1;
  const first = h.uploader(file);
  bucket.answerOnce(3, 422);
  await first.run();
  expect(first.snapshot.phase).toBe("failed");
  expect([...bucket.partsOf([...h.gateway.content.uploads.keys()][0] ?? "").keys()]).toEqual([
    1, 2,
  ]);
  const stored = localStorage.getItem(RESUME_KEY) ?? "";
  expect(stored).not.toContain("book.pdf");

  const sentBefore = bucket.received.length;
  const second = harness(h.gateway);
  const again = second.uploader(fileOf("book.pdf", 20 * MIB));
  await again.run();
  expect(again.snapshot.phase).toBe("done");
  expect(bucket.received.length - sentBefore).toBe(1);
  expect(bucket.received.at(-1)?.n).toBe(3);
  expect(h.gateway.content.uploads.size).toBe(1);
  const join = h.gateway.calls.filter((call) => call.path.endsWith("/complete")).at(-1);
  expect((join?.body as { etags: unknown[] }).etags).toHaveLength(3);
});

test("f01_r02_part_without_stored_etag_is_sent_again", async () => {
  const h = harness();
  const bucket = h.gateway.content.bucket;
  const file = fileOf("book.pdf", 20 * MIB);
  const first = h.uploader(file);
  bucket.answerOnce(3, 422);
  await first.run();
  const uploadId = [...h.gateway.content.uploads.keys()][0] ?? "";
  const sha = Object.keys(JSON.parse(localStorage.getItem(RESUME_KEY) ?? "{}") as object)[0] ?? "";
  h.store.save(sha, uploadId, new Map([[1, `etag-1-${String(8 * MIB)}`]]));
  const before = bucket.received.length;
  await harness(h.gateway)
    .uploader(fileOf("book.pdf", 20 * MIB))
    .run();
  expect(
    bucket.received
      .slice(before)
      .map((part) => part.n)
      .sort(),
  ).toEqual([2, 3]);
});

test("f01_r02_expired_link_gets_fresh_links", async () => {
  const h = harness();
  const bucket = h.gateway.content.bucket;
  bucket.answerOnce(2, 403);
  const upload = h.uploader(fileOf("book.pdf", 20 * MIB));
  await upload.run();
  expect(upload.snapshot.phase).toBe("done");
  expect(h.gateway.content.calls.filter((call) => call === "createUpload")).toHaveLength(2);
  expect(h.gateway.content.uploads.size).toBe(1);
  expect(bucket.received.filter((part) => part.n === 2).at(-1)?.url).toContain("v=2");
  expect(bucket.countOf(1)).toBe(1);
});

test("f01_r02_expired_upload_starts_once_from_the_start", async () => {
  const h = harness();
  h.gateway.content.getUploadScripts.push({ status: 404, code: "NOT_FOUND" });
  const ok = h.uploader(fileOf("a.pdf", 1 * MIB));
  await ok.run();
  expect(ok.snapshot.phase).toBe("done");
  expect(h.gateway.content.calls.filter((call) => call === "createUpload")).toHaveLength(2);

  const loop = harness();
  loop.gateway.content.getUploadScripts.push(
    { status: 404, code: "NOT_FOUND" },
    { status: 404, code: "NOT_FOUND" },
    { status: 404, code: "NOT_FOUND" },
  );
  const bad = loop.uploader(fileOf("b.pdf", 1 * MIB));
  await bad.run();
  expect(bad.snapshot.phase).toBe("failed");
  expect(loop.gateway.content.calls.filter((call) => call === "createUpload")).toHaveLength(2);
});

test("f01_r09_each_join_error_has_its_own_text_and_is_final", async () => {
  const codes = [
    ["TYPE_MISMATCH", 415],
    ["FILE_CORRUPT", 422],
    ["FILE_INFECTED", 422],
  ] as const;
  for (const [code, status] of codes) {
    const h = harness();
    h.gateway.content.joinScripts.set("x.pdf", [{ status, code }]);
    const upload = h.uploader(fileOf("x.pdf", MIB));
    await upload.run();
    expect(upload.snapshot).toMatchObject({ phase: "failed", error: code, retryable: false });
  }
  const h = harness();
  h.gateway.content.createUploadScripts.push({ status: 413, code: "FILE_TOO_LARGE" });
  const big = h.uploader(fileOf("x.pdf", MIB));
  await big.run();
  expect(big.snapshot).toMatchObject({
    phase: "failed",
    error: "FILE_TOO_LARGE",
    retryable: false,
  });
});

test("f01_r09_parts_missing_sends_only_named_parts_twice_max", async () => {
  const h = harness();
  const missing = {
    status: 409,
    code: "PARTS_MISSING",
    errors: [{ field: "etags[1]", code: "MISSING" }],
  };
  h.gateway.content.joinScripts.set("x.pdf", [missing]);
  const upload = h.uploader(fileOf("x.pdf", 20 * MIB));
  await upload.run();
  expect(upload.snapshot.phase).toBe("done");
  expect(h.gateway.content.bucket.countOf(2)).toBe(2);
  expect(h.gateway.content.bucket.countOf(1)).toBe(1);

  const again = harness();
  again.gateway.content.joinScripts.set("y.pdf", [missing, missing, missing]);
  const failing = again.uploader(fileOf("y.pdf", 20 * MIB));
  await failing.run();
  expect(failing.snapshot).toMatchObject({ phase: "failed", error: "PARTS_MISSING" });
  expect(again.gateway.content.bucket.countOf(2)).toBe(3);
});

test("f01_r09_rate_limited_join_counts_down", async () => {
  const h = harness();
  h.gateway.content.joinScripts.set("x.pdf", [
    { status: 429, code: "RATE_LIMITED", retryAfter: 3 },
  ]);
  const upload = h.uploader(fileOf("x.pdf", MIB));
  await upload.run();
  expect(upload.snapshot.phase).toBe("done");
  const counts = h.snapshots.flatMap((s) => (s.phase === "rate_limited" ? [s.retryInSeconds] : []));
  expect(counts).toEqual([3, 2, 1]);
  expect(h.waits).toEqual([1000, 1000, 1000]);
});

test("f01_r02_missing_etag_header_fails_with_its_own_code", async () => {
  const h = harness();
  h.gateway.content.bucket.omitEtag = true;
  const upload = h.uploader(fileOf("x.pdf", MIB));
  await upload.run();
  expect(upload.snapshot).toMatchObject({
    phase: "failed",
    error: "UPLOAD_NO_ETAG",
    retryable: false,
  });
});

test("f01_r02_online_failures_are_counted_with_growing_waits_then_fail_and_retry_continues", async () => {
  const h = harness();
  const bucket = h.gateway.content.bucket;
  for (let i = 0; i < 6; i += 1) {
    bucket.dropOnce(1);
  }
  const upload = h.uploader(fileOf("x.pdf", MIB));
  await upload.run();
  expect(upload.snapshot).toMatchObject({
    phase: "failed",
    error: "UPLOAD_NETWORK",
    retryable: true,
  });
  expect(h.waits).toEqual([1000, 2000, 4000, 8000, 16000]);
  await upload.run();
  expect(upload.snapshot.phase).toBe("done");
});

test("f01_r02_cancel_aborts_requests_and_cancels_upload", async () => {
  const h = harness();
  const bucket = h.gateway.content.bucket;
  const upload = h.uploader(fileOf("x.pdf", 20 * MIB));
  bucket.onPut = () => {
    void upload.cancel();
  };
  await upload.run();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(upload.snapshot.phase).toBe("cancelled");
  expect(h.gateway.content.calls).toContain("cancelUpload");

  const blocked = harness();
  blocked.gateway.content.cancelScripts.push({ status: 409, code: "IN_USE" });
  const stays = blocked.uploader(fileOf("y.pdf", 20 * MIB));
  blocked.gateway.content.bucket.onPut = () => {
    void stays.cancel();
  };
  await stays.run();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(stays.snapshot).toMatchObject({ phase: "failed", error: "IN_USE" });
});
