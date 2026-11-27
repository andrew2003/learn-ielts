import { beforeEach, expect, test, vi } from "vitest";

import { MAX_DECODE_BYTES, clearPeakCache, computePeaks, loadPeaks } from "./peaks";

beforeEach(() => {
  clearPeakCache();
});

test("f01_r06_peaks", () => {
  const sine = Float32Array.from({ length: 4000 }, (_, i) => Math.sin((i / 4000) * Math.PI * 40));
  const loud = computePeaks(sine, 100);
  expect(loud.max).toHaveLength(100);
  expect(Math.max(...loud.max)).toBeGreaterThan(0.95);
  expect(Math.min(...loud.min)).toBeLessThan(-0.95);
  const quiet = computePeaks(new Float32Array(4000), 100);
  expect(Math.max(...quiet.max)).toBe(0);
  expect(Math.min(...quiet.min)).toBe(0);
  const empty = computePeaks([], 50);
  expect(empty.max).toHaveLength(50);
  expect(Math.max(...empty.max)).toBe(0);
});

test("f01_r06_long_file_has_no_waveform", async () => {
  const decode = vi.fn();
  const body = new ReadableStream<Uint8Array>({
    pull() {
      throw new Error("the body must not be read");
    },
  });
  const fetchAudio = vi.fn(() =>
    Promise.resolve(
      new Response(body, {
        headers: { "Content-Length": String(41 * 1024 * 1024) },
      }),
    ),
  );
  const result = await loadPeaks(
    "file-a",
    "https://files.test/a",
    { fetchAudio, decode },
    new AbortController().signal,
  );
  expect(result).toEqual({ status: "too_long" });
  expect(decode).not.toHaveBeenCalled();
  expect(MAX_DECODE_BYTES).toBe(40 * 1024 * 1024);
});

test("f01_r06_unannounced_long_body_stops_at_the_limit", async () => {
  const chunk = new Uint8Array(1024 * 1024);
  let sent = 0;
  const body = new ReadableStream<Uint8Array>({
    pull(controller) {
      sent += 1;
      controller.enqueue(chunk);
      if (sent > 100) {
        controller.close();
      }
    },
  });
  const decode = vi.fn();
  const result = await loadPeaks(
    "file-b",
    "https://files.test/b",
    { fetchAudio: () => Promise.resolve(new Response(body)), decode },
    new AbortController().signal,
  );
  expect(result).toEqual({ status: "too_long" });
  expect(sent).toBeLessThan(60);
  expect(decode).not.toHaveBeenCalled();
});

test("f01_r06_peaks_fetch_error_and_cache", async () => {
  const signal = new AbortController().signal;
  const failing = await loadPeaks(
    "file-c",
    "https://files.test/c",
    { fetchAudio: () => Promise.reject(new TypeError("blocked")), decode: vi.fn() },
    signal,
  );
  expect(failing).toEqual({ status: "unavailable" });
  const decode = vi.fn(() => Promise.resolve(Float32Array.from([0.5, -0.5, 0.25, -0.25])));
  const fetchAudio = vi.fn(() => Promise.resolve(new Response(new Uint8Array(8))));
  const ok = await loadPeaks("file-d", "https://files.test/d", { fetchAudio, decode }, signal, 2);
  expect(ok.status).toBe("ok");
  await loadPeaks("file-d", "https://files.test/d", { fetchAudio, decode }, signal, 2);
  expect(fetchAudio).toHaveBeenCalledTimes(1);
});
