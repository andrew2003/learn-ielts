import { sha256 as createSha256 } from "@noble/hashes/sha2.js";

export const HASH_SLICE_BYTES = 4 * 1024 * 1024;

export interface HashOptions {
  signal?: AbortSignal;
  onProgress?: (done: number, total: number) => void;
}

function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function yieldToBrowser(): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, 0);
  });
}

/** SHA-256 of a file read in 4 MiB slices, so a 200 MiB file never sits in memory whole. */
export async function sha256OfFile(file: Blob, options: HashOptions = {}): Promise<string> {
  const hash = createSha256.create();
  let offset = 0;
  while (offset < file.size) {
    if (options.signal?.aborted === true) {
      throw new DOMException("Aborted", "AbortError");
    }
    const end = Math.min(offset + HASH_SLICE_BYTES, file.size);
    const chunk = await file.slice(offset, end).arrayBuffer();
    hash.update(new Uint8Array(chunk));
    offset = end;
    options.onProgress?.(offset, file.size);
    await yieldToBrowser();
  }
  if (options.signal?.aborted === true) {
    throw new DOMException("Aborted", "AbortError");
  }
  return toHex(hash.digest());
}
