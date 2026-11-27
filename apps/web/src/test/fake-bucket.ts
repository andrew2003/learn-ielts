import { TransportError } from "../features/import/upload/transport";
import type { PutPartInput, Transport } from "../features/import/upload/transport";

export interface ReceivedPart {
  uploadId: string;
  n: number;
  bytes: number;
  url: string;
}

interface Fault {
  kind: "drop" | "status";
  n: number;
  afterBytes: number;
  status: number;
}

/** The object store behind the pre-signed links; it is also the upload transport of the tests. */
export class FakeBucket implements Transport {
  readonly received: ReceivedPart[] = [];
  /** Called before every part is stored; a test can go offline from here. */
  onPut: ((part: ReceivedPart) => void) | null = null;
  omitEtag = false;
  private readonly stored = new Map<string, Map<number, string>>();
  private readonly faults: Fault[] = [];

  /** The next put of part `n` loses the connection after `afterBytes` bytes. */
  dropOnce(n: number, afterBytes = 0): void {
    this.faults.push({ kind: "drop", n, afterBytes, status: 0 });
  }

  /** The next put of part `n` is answered with `status` (403 is an expired link). */
  answerOnce(n: number, status: number): void {
    this.faults.push({ kind: "status", n, afterBytes: 0, status });
  }

  partsOf(uploadId: string): Map<number, string> {
    return this.stored.get(uploadId) ?? new Map<number, string>();
  }

  countOf(n: number): number {
    return this.received.filter((part) => part.n === n).length;
  }

  forget(uploadId: string): void {
    this.stored.delete(uploadId);
  }

  putPart(input: PutPartInput): Promise<{ etag: string | null }> {
    const match = /\/u\/([^/?]+)\/(\d+)/.exec(input.url);
    if (match === null) {
      return Promise.reject(new TransportError(404));
    }
    const uploadId = match[1] ?? "";
    const n = Number(match[2]);
    const part: ReceivedPart = { uploadId, n, bytes: input.blob.size, url: input.url };
    this.onPut?.(part);
    const index = this.faults.findIndex((fault) => fault.n === n);
    const fault = index === -1 ? undefined : this.faults.splice(index, 1)[0];
    if (fault?.kind === "drop") {
      input.onProgress(Math.min(fault.afterBytes, input.blob.size));
      return Promise.reject(new TransportError(null));
    }
    if (fault?.kind === "status") {
      return Promise.reject(new TransportError(fault.status));
    }
    if (input.signal.aborted) {
      return Promise.reject(new DOMException("Aborted", "AbortError"));
    }
    input.onProgress(input.blob.size);
    this.received.push(part);
    const etag = `etag-${String(n)}-${String(input.blob.size)}`;
    const parts = this.stored.get(uploadId) ?? new Map<number, string>();
    parts.set(n, etag);
    this.stored.set(uploadId, parts);
    return Promise.resolve({ etag: this.omitEtag ? null : etag });
  }
}
