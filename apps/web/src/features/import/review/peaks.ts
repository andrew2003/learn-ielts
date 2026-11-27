export const PEAK_BINS = 2000;
/** A longer file is not decoded: it would need more than a gigabyte of memory. */
export const MAX_DECODE_BYTES = 40 * 1024 * 1024;

export interface Peaks {
  min: Float32Array;
  max: Float32Array;
}

export type PeakResult =
  { status: "ok"; peaks: Peaks } | { status: "too_long" } | { status: "unavailable" };

export function computePeaks(samples: ArrayLike<number>, bins: number): Peaks {
  const min = new Float32Array(bins);
  const max = new Float32Array(bins);
  const count = samples.length;
  if (count === 0) {
    return { min, max };
  }
  for (let bin = 0; bin < bins; bin += 1) {
    const from = Math.floor((bin * count) / bins);
    const to = Math.max(from + 1, Math.floor(((bin + 1) * count) / bins));
    let low = 0;
    let high = 0;
    for (let at = from; at < to && at < count; at += 1) {
      const value = samples[at] ?? 0;
      low = Math.min(low, value);
      high = Math.max(high, value);
    }
    min[bin] = low;
    max[bin] = high;
  }
  return { min, max };
}

export interface PeakDeps {
  fetchAudio: (url: string, signal: AbortSignal) => Promise<Response>;
  decode: (data: ArrayBuffer) => Promise<ArrayLike<number>>;
}

const cache = new Map<string, PeakResult>();

export function clearPeakCache(): void {
  cache.clear();
}

async function readLimited(response: Response, limit: number): Promise<ArrayBuffer | null> {
  const reader = response.body?.getReader();
  if (reader === undefined) {
    const whole = await response.arrayBuffer();
    return whole.byteLength > limit ? null : whole;
  }
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) {
      break;
    }
    total += value.byteLength;
    if (total > limit) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const joined = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    joined.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return joined.buffer;
}

/** Waveform data of one file, cached by `fileId`. A failure of any kind means "no waveform". */
export async function loadPeaks(
  fileId: string,
  url: string,
  deps: PeakDeps,
  signal: AbortSignal,
  bins: number = PEAK_BINS,
): Promise<PeakResult> {
  const known = cache.get(fileId);
  if (known !== undefined) {
    return known;
  }
  let result: PeakResult;
  try {
    const response = await deps.fetchAudio(url, signal);
    const length = Number(response.headers.get("Content-Length") ?? "0");
    if (!response.ok) {
      return { status: "unavailable" };
    }
    if (length > MAX_DECODE_BYTES) {
      result = { status: "too_long" };
    } else {
      const data = await readLimited(response, MAX_DECODE_BYTES);
      result =
        data === null
          ? { status: "too_long" }
          : { status: "ok", peaks: computePeaks(await deps.decode(data), bins) };
    }
  } catch {
    return { status: "unavailable" };
  }
  cache.set(fileId, result);
  return result;
}
