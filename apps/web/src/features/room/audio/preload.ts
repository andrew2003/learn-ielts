import { sha256 as createSha256 } from "@noble/hashes/sha2.js";

import type { MediaLink } from "../../../api/content";
import { ApiError, NetworkError } from "../../../api/errors";
import type { PartPlan } from "./plan";
import { getAudio, putAudio } from "./store";

export type PreloadCode = "AUDIO_CORRUPT" | "AUDIO_NETWORK" | "AUDIO_UNAVAILABLE";

export class PreloadError extends Error {
  readonly code: PreloadCode;
  constructor(code: PreloadCode) {
    super(code);
    this.name = "PreloadError";
    this.code = code;
  }
}

/** The network the preloader uses; tests replace it. */
export const preloadEnv: { fetch: (url: string) => Promise<Response>; now: () => number } = {
  fetch: (url) => globalThis.fetch(url),
  now: () => Date.now(),
};

export interface PreloadDeps {
  userId: string;
  /** Pre-signed links for audio ids. The link never leaves this module. */
  createLinks: (ids: string[]) => Promise<MediaLink[]>;
  /** Set when the room closes: nothing more is downloaded or stored. */
  signal?: AbortSignal;
}

function stopped(deps: PreloadDeps): boolean {
  return deps.signal?.aborted === true;
}

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function sha256Hex(bytes: ArrayBuffer): string {
  return toHex(createSha256(new Uint8Array(bytes)));
}

async function download(
  link: string,
  onProgress: (percent: number) => void,
): Promise<{ bytes: ArrayBuffer; sha256: string }> {
  let response: Response;
  try {
    response = await preloadEnv.fetch(link);
  } catch {
    throw new PreloadError("AUDIO_NETWORK");
  }
  if (!response.ok) {
    throw new PreloadError(response.status >= 500 ? "AUDIO_NETWORK" : "AUDIO_UNAVAILABLE");
  }
  const total = Number(response.headers.get("Content-Length"));
  const hash = createSha256.create();
  const chunks: Uint8Array[] = [];
  let received = 0;
  try {
    if (response.body === null) {
      const whole = new Uint8Array(await response.arrayBuffer());
      hash.update(whole);
      chunks.push(whole);
      received = whole.byteLength;
    } else {
      const reader = response.body.getReader();
      for (;;) {
        const { done, value } = await reader.read();
        if (done) {
          break;
        }
        hash.update(value);
        chunks.push(value);
        received += value.byteLength;
        if (Number.isFinite(total) && total > 0) {
          onProgress(Math.min(Math.floor((received / total) * 100), 99));
        }
      }
    }
  } catch {
    throw new PreloadError("AUDIO_NETWORK");
  }
  const bytes = new Uint8Array(received);
  let at = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, at);
    at += chunk.byteLength;
  }
  return { bytes: bytes.buffer, sha256: toHex(hash.digest()) };
}

async function link(deps: PreloadDeps, mediaId: string): Promise<string> {
  try {
    const [first] = await deps.createLinks([mediaId]);
    if (first === undefined) {
      throw new PreloadError("AUDIO_UNAVAILABLE");
    }
    return first.url;
  } catch (error) {
    if (error instanceof PreloadError) {
      throw error;
    }
    if (error instanceof NetworkError || (error instanceof ApiError && error.status >= 500)) {
      throw new PreloadError("AUDIO_NETWORK");
    }
    throw new PreloadError("AUDIO_UNAVAILABLE");
  }
}

/**
 * Makes sure the bytes of one part are on this device and match the hash of the plan.
 * A wrong hash is downloaded once more; a second wrong hash is reported as corrupt.
 */
export async function preloadPart(
  deps: PreloadDeps,
  plan: PartPlan,
  onProgress: (percent: number) => void,
): Promise<void> {
  if (stopped(deps)) {
    throw new PreloadError("AUDIO_NETWORK");
  }
  const cached = await getAudio(deps.userId, plan.sha256);
  if (cached !== null && sha256Hex(cached) === plan.sha256) {
    onProgress(100);
    return;
  }
  for (let round = 0; round < 2; round += 1) {
    onProgress(0);
    const url = await link(deps, plan.mediaId);
    if (stopped(deps)) {
      throw new PreloadError("AUDIO_NETWORK");
    }
    const { bytes, sha256 } = await download(url, onProgress);
    if (stopped(deps)) {
      throw new PreloadError("AUDIO_NETWORK");
    }
    if (sha256 === plan.sha256) {
      await putAudio(deps.userId, plan.sha256, bytes, preloadEnv.now());
      onProgress(100);
      return;
    }
  }
  throw new PreloadError("AUDIO_CORRUPT");
}

/** Runs the parts with at most two downloads at once; resolves each part's own result. */
export async function preloadAll(
  deps: PreloadDeps,
  plans: readonly PartPlan[],
  report: (part: number, state: { percent: number } | { code: PreloadCode } | "ready") => void,
  limit = 2,
): Promise<void> {
  const queue = [...plans];
  const worker = async () => {
    for (let plan = queue.shift(); plan !== undefined; plan = queue.shift()) {
      if (stopped(deps)) {
        return;
      }
      try {
        await preloadPart(deps, plan, (percent) => {
          report(plan.part, { percent });
        });
        if (!stopped(deps)) {
          report(plan.part, "ready");
        }
      } catch (error) {
        if (stopped(deps)) {
          return;
        }
        report(plan.part, {
          code: error instanceof PreloadError ? error.code : "AUDIO_NETWORK",
        });
      }
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, plans.length) }, worker));
}
