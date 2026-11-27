export class TransportError extends Error {
  /** `null` means the connection failed before any answer. */
  readonly status: number | null;

  constructor(status: number | null) {
    super(status === null ? "The connection failed." : `Part upload answered ${String(status)}.`);
    this.name = "TransportError";
    this.status = status;
  }
}

export interface PutPartInput {
  url: string;
  blob: Blob;
  signal: AbortSignal;
  onProgress: (loaded: number) => void;
}

export interface Transport {
  /** Resolves with the `ETag` header, or `null` when the store did not give a readable one. */
  putPart: (input: PutPartInput) => Promise<{ etag: string | null }>;
}
