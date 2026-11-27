import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import "../../../test/idb";
import { buildTimeline } from "./plan";
import type { PartPlan } from "./plan";
import { preloadAll, preloadEnv, preloadPart, sha256Hex } from "./preload";
import type { PreloadDeps } from "./preload";
import { evictAudio, getAudio, hasAudio, putAudio } from "./store";
import { purgeUser } from "../store/purge";
import type { AttemptAudio } from "./types";

const A = "0192f3c0-0000-7000-8000-00000000000a";
const B = "0192f3c0-0000-7000-8000-00000000000b";
const DAY = 24 * 3600 * 1000;

const bytesOf = (seed: number, size = 4096): ArrayBuffer => {
  const array = new Uint8Array(size);
  for (let i = 0; i < size; i += 1) {
    array[i] = (i * 7 + seed) % 251;
  }
  return array.buffer;
};

const plan = (part: number, bytes: ArrayBuffer): PartPlan => {
  const entry: AttemptAudio = {
    part,
    media_id: `0192f9a0-0000-7000-8000-00000000000${String(part)}`,
    duration_ms: 1000,
    sha256: sha256Hex(bytes),
  };
  const [first] = buildTimeline([entry]).parts;
  if (first === undefined) {
    throw new Error("no part");
  }
  return first;
};

const saved = { ...preloadEnv };
afterEach(() => {
  Object.assign(preloadEnv, saved);
});

function deps(userId = A) {
  const links: string[] = [];
  const value: PreloadDeps = {
    userId,
    createLinks: (ids) => {
      links.push(...ids);
      return Promise.resolve(
        ids.map((id) => ({ url: `https://media.test/${id}`, expires_at: "2026-11-27T12:00:00Z" })),
      );
    },
  };
  return { value, links };
}

function serve(bodies: ArrayBuffer[]) {
  const urls: string[] = [];
  let next = 0;
  preloadEnv.fetch = (url) => {
    urls.push(url);
    const body = bodies[Math.min(next, bodies.length - 1)] ?? new ArrayBuffer(0);
    next += 1;
    const half = Math.floor(body.byteLength / 2);
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new Uint8Array(body.slice(0, half)));
        controller.enqueue(new Uint8Array(body.slice(half)));
        controller.close();
      },
    });
    return Promise.resolve(
      new Response(stream, { headers: { "Content-Length": String(body.byteLength) } }),
    );
  };
  return urls;
}

describe("audio preload", () => {
  test("a good download is stored with progress, and a cached part is not downloaded again", async () => {
    const bytes = bytesOf(1);
    const urls = serve([bytes]);
    const d = deps();
    const progress: number[] = [];
    await preloadPart(d.value, plan(1, bytes), (p) => progress.push(p));
    expect(urls).toHaveLength(1);
    expect(progress).toContain(50);
    expect(progress.at(-1)).toBe(100);
    expect(await getAudio(A, sha256Hex(bytes))).not.toBeNull();
    await preloadPart(d.value, plan(1, bytes), () => undefined);
    expect(urls).toHaveLength(1);
    expect(d.links).toHaveLength(1);
  });

  test("f03_r08_a_corrupt_part_is_downloaded_once_more_then_reported", async () => {
    const good = bytesOf(2);
    const wrong = bytesOf(3);
    const urls = serve([wrong, wrong]);
    const d = deps();
    await expect(preloadPart(d.value, plan(2, good), () => undefined)).rejects.toMatchObject({
      code: "AUDIO_CORRUPT",
    });
    expect(urls).toHaveLength(2);
    expect(await hasAudio(A, sha256Hex(good))).toBe(false);
    expect(await hasAudio(A, sha256Hex(wrong))).toBe(false);
    // A right second download recovers.
    const again = serve([wrong, good]);
    await preloadPart(d.value, plan(2, good), () => undefined);
    expect(again).toHaveLength(2);
    expect(await hasAudio(A, sha256Hex(good))).toBe(true);
  });

  test("a network failure is reported as a code and the other parts go on", async () => {
    const one = bytesOf(4);
    const two = bytesOf(5);
    const p1 = plan(1, one);
    const p2 = plan(2, two);
    preloadEnv.fetch = (url) =>
      url.endsWith("1")
        ? Promise.reject(new TypeError("Failed to fetch"))
        : Promise.resolve(new Response(two));
    const seen: Record<number, unknown> = {};
    await preloadAll(deps().value, [p1, p2], (part, state) => {
      seen[part] = state;
    });
    expect(seen[1]).toEqual({ code: "AUDIO_NETWORK" });
    expect(seen[2]).toBe("ready");
  });

  test("at most two downloads run at once", async () => {
    const parts = [1, 2, 3, 4].map((n) => ({ n, bytes: bytesOf(10 + n) }));
    let active = 0;
    let peak = 0;
    preloadEnv.fetch = async (url) => {
      active += 1;
      peak = Math.max(peak, active);
      await new Promise((resolve) => setTimeout(resolve, 15));
      active -= 1;
      const found = parts.find((p) => url.endsWith(String(p.n)));
      return new Response(found?.bytes);
    };
    await preloadAll(
      deps().value,
      parts.map((p) => plan(p.n, p.bytes)),
      () => undefined,
    );
    expect(peak).toBe(2);
  });
});

describe("audio store", () => {
  beforeEach(() => {
    vi.useRealTimers();
  });

  test("f02_r22_audio_cache_keeps_7_days_and_is_private_to_the_user", async () => {
    const now = Date.parse("2026-11-27T10:00:00Z");
    await putAudio(A, "sha-six", bytesOf(1), now - 6 * DAY);
    await putAudio(A, "sha-eight", bytesOf(2), now - 8 * DAY);
    await putAudio(B, "sha-eight", bytesOf(3), now - 1 * DAY);
    expect(await getAudio(B, "sha-six")).toBeNull();
    const removed = await evictAudio(now);
    expect(removed).toEqual([`${A}|sha-eight`]);
    expect(await getAudio(A, "sha-six")).not.toBeNull();
    expect(await getAudio(A, "sha-eight")).toBeNull();
    expect(await getAudio(B, "sha-eight")).not.toBeNull();
    await purgeUser(A);
    await purgeUser(B);
    expect(await getAudio(A, "sha-six")).toBeNull();
    expect(await getAudio(B, "sha-eight")).toBeNull();
    expect(await hasAudio(A, "sha-six")).toBe(false);
  });

  test("over the cap the oldest go first", async () => {
    const now = Date.parse("2026-11-27T10:00:00Z");
    await putAudio(A, "old", new ArrayBuffer(400), now - 3 * DAY);
    await putAudio(A, "mid", new ArrayBuffer(400), now - 2 * DAY);
    await putAudio(A, "new", new ArrayBuffer(400), now - 1 * DAY);
    const removed = await evictAudio(now, { maxBytes: 900 });
    expect(removed).toEqual([`${A}|old`]);
    expect(await hasAudio(A, "new")).toBe(true);
  });
});
