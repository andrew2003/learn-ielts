import type { ApiClient } from "../../../api/client";
import type { Upload, UploadedFile, UploadState } from "../../../api/content";
import { ApiError, NetworkError } from "../../../api/errors";
import { ResumeStore } from "./resume-store";
import { sha256OfFile } from "./sha256";
import { TransportError } from "./transport";
import type { Transport } from "./transport";

export type UploadPhase =
  | "queued"
  | "hashing"
  | "starting"
  | "uploading"
  | "joining"
  | "waiting_network"
  | "rate_limited"
  | "done"
  | "failed"
  | "cancelled";

export interface UploadSnapshot {
  phase: UploadPhase;
  /** 0 to 1 while the file is being checked. */
  hashed: number;
  bytesDone: number;
  total: number;
  error: string | null;
  retryable: boolean;
  retryInSeconds: number | null;
  file: UploadedFile | null;
}

export type UploadApi = Pick<
  ApiClient,
  "createUpload" | "getUpload" | "cancelUpload" | "completeUpload"
>;

export interface Network {
  isOnline: () => boolean;
  whenOnline: (signal: AbortSignal) => Promise<void>;
}

export interface UploaderDeps {
  api: UploadApi;
  transport: Transport;
  store: ResumeStore;
  network: Network;
  sleep: (milliseconds: number, signal: AbortSignal) => Promise<void>;
  random: () => number;
  newKey: () => string;
  partConcurrency?: number;
}

export const PART_CONCURRENCY = 3;
export const FILE_CONCURRENCY = 2;
export const RETRY_WAITS_SECONDS = [1, 2, 4, 8, 16] as const;
const JOIN_ROUNDS = 2;
const LINK_REFRESHES = 3;
const FILE_ERRORS = new Set([
  "TYPE_MISMATCH",
  "FILE_CORRUPT",
  "FILE_INFECTED",
  "FILE_TOO_LARGE",
  "UNSUPPORTED_FILE_TYPE",
]);

class Failure extends Error {
  constructor(
    readonly code: string,
    readonly retryable: boolean,
  ) {
    super(code);
  }
}

class Expired extends Error {}

type Kind = "network" | "retry" | "rate" | "other";

function classify(error: unknown): Kind {
  if (error instanceof NetworkError) {
    return "network";
  }
  if (error instanceof TransportError) {
    if (error.status === null) {
      return "network";
    }
    return error.status >= 500 || error.status === 408 || error.status === 429 ? "retry" : "other";
  }
  if (error instanceof ApiError) {
    if (error.status === 429) {
      return "rate";
    }
    return error.status >= 500 ? "retry" : "other";
  }
  return "other";
}

function aborted(): DOMException {
  return new DOMException("Aborted", "AbortError");
}

function isAborted(signal: AbortSignal): boolean {
  return signal.aborted;
}

function isAbort(error: unknown): boolean {
  return error instanceof DOMException && error.name === "AbortError";
}

export class FileUploader {
  private snap: UploadSnapshot;
  private control = new AbortController();
  private sha: string | null = null;
  private uploadId: string | null = null;
  private cancelling = false;
  private links = new Map<number, string>();
  private refreshing: Promise<void> | null = null;
  private refreshes = 0;
  private readonly inFlight = new Map<number, number>();
  private etags = new Map<number, string>();
  private partSize = 0;

  constructor(
    readonly file: File,
    private readonly deps: UploaderDeps,
    private readonly onChange: (snapshot: UploadSnapshot) => void,
  ) {
    this.snap = {
      phase: "queued",
      hashed: 0,
      bytesDone: 0,
      total: file.size,
      error: null,
      retryable: false,
      retryInSeconds: null,
      file: null,
    };
  }

  get snapshot(): UploadSnapshot {
    return this.snap;
  }

  private set(patch: Partial<UploadSnapshot>): void {
    this.snap = { ...this.snap, ...patch };
    this.onChange(this.snap);
  }

  /** Runs to a final state; call again after a retryable failure to carry on. */
  async run(): Promise<void> {
    this.control = new AbortController();
    this.cancelling = false;
    this.refreshes = 0;
    this.set({ error: null, retryable: false, retryInSeconds: null });
    try {
      await this.execute(this.control.signal);
    } catch (error) {
      if (this.wasCancelled() || isAbort(error)) {
        return;
      }
      if (error instanceof Failure) {
        this.set({ phase: "failed", error: error.code, retryable: error.retryable });
        return;
      }
      if (error instanceof ApiError) {
        this.set({ phase: "failed", error: error.code, retryable: error.status >= 500 });
        return;
      }
      if (error instanceof NetworkError) {
        this.set({ phase: "failed", error: "UPLOAD_NETWORK", retryable: true });
        return;
      }
      this.set({ phase: "failed", error: "INTERNAL", retryable: true });
    }
  }

  private wasCancelled(): boolean {
    return this.cancelling;
  }

  /** Stops the requests and leaves the stored parts for a later run. */
  suspend(): void {
    this.cancelling = true;
    this.control.abort();
  }

  async cancel(): Promise<void> {
    const active = !["done", "failed", "cancelled"].includes(this.snap.phase);
    this.cancelling = true;
    this.control.abort();
    if (!active && this.snap.phase !== "failed") {
      return;
    }
    if (this.uploadId === null) {
      this.set({ phase: "cancelled" });
      return;
    }
    try {
      await this.deps.api.cancelUpload(this.uploadId, this.deps.newKey());
      if (this.sha !== null) {
        this.deps.store.drop(this.sha);
      }
      this.set({ phase: "cancelled", error: null });
    } catch (error) {
      if (error instanceof ApiError && error.code === "IN_USE") {
        this.set({ phase: "failed", error: "IN_USE", retryable: false });
      } else if (error instanceof ApiError && error.status === 404) {
        this.set({ phase: "cancelled" });
      } else {
        this.set({ phase: "failed", error: "UPLOAD_NETWORK", retryable: false });
      }
    }
  }

  private async execute(signal: AbortSignal): Promise<void> {
    if (this.sha === null) {
      this.set({ phase: "hashing", hashed: 0 });
      this.sha = await sha256OfFile(this.file, {
        signal,
        onProgress: (done, total) => {
          this.set({ hashed: done / total });
        },
      });
    }
    let restarted = false;
    for (;;) {
      try {
        await this.transfer(signal);
        return;
      } catch (error) {
        if (!(error instanceof Expired)) {
          throw error;
        }
        this.deps.store.drop(this.sha);
        this.uploadId = null;
        if (restarted) {
          throw new Failure("NOT_FOUND", true);
        }
        restarted = true;
      }
    }
  }

  private async open(signal: AbortSignal): Promise<Upload> {
    const sha = this.sha ?? "";
    const key = this.deps.newKey();
    try {
      return await this.retrying(
        () =>
          this.deps.api.createUpload(
            {
              filename: this.file.name,
              size_bytes: this.file.size,
              sha256: sha,
              purpose: "import",
            },
            key,
          ),
        signal,
      );
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) {
        throw new Expired();
      }
      throw error;
    }
  }

  private async transfer(signal: AbortSignal): Promise<void> {
    const sha = this.sha ?? "";
    this.set({ phase: "starting" });
    const upload = await this.open(signal);
    this.uploadId = upload.upload_id;
    this.partSize = upload.part_size_bytes;
    this.links = new Map(upload.parts.map((part) => [part.n, part.url]));
    const stored = this.deps.store.get(sha);
    this.etags = stored?.uploadId === upload.upload_id ? stored.etags : new Map<number, string>();
    let state: UploadState;
    try {
      state = await this.retrying(() => this.deps.api.getUpload(upload.upload_id), signal);
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) {
        throw new Expired();
      }
      throw error;
    }
    const done = new Set(state.parts_done);
    for (const n of [...this.etags.keys()]) {
      if (!done.has(n)) {
        this.etags.delete(n);
      }
    }
    this.deps.store.save(sha, upload.upload_id, this.etags);
    const count = upload.parts.length;
    this.inFlight.clear();
    this.report();
    this.set({ phase: "uploading" });
    await this.sendParts(
      Array.from({ length: count }, (_, index) => index + 1).filter((n) => !this.etags.has(n)),
      signal,
    );
    await this.join(count, signal);
  }

  private partLength(n: number): number {
    return Math.max(0, Math.min(this.partSize, this.file.size - (n - 1) * this.partSize));
  }

  private report(): void {
    let bytes = 0;
    for (const n of this.etags.keys()) {
      bytes += this.partLength(n);
    }
    for (const loaded of this.inFlight.values()) {
      bytes += loaded;
    }
    this.set({ bytesDone: Math.min(bytes, this.file.size) });
  }

  private async sendParts(numbers: number[], signal: AbortSignal): Promise<void> {
    const queue = [...numbers];
    const outcome: { failure: Error | null } = { failure: null };
    const worker = async () => {
      for (;;) {
        const n = outcome.failure === null ? queue.shift() : undefined;
        if (n === undefined) {
          return;
        }
        try {
          await this.sendPart(n, signal);
        } catch (error) {
          outcome.failure ??= error instanceof Error ? error : new Error("Upload failed.");
          queue.length = 0;
        }
      }
    };
    const workers = Array.from({ length: this.deps.partConcurrency ?? PART_CONCURRENCY }, worker);
    await Promise.all(workers);
    if (outcome.failure !== null) {
      throw outcome.failure;
    }
  }

  private async sendPart(n: number, signal: AbortSignal): Promise<void> {
    const start = (n - 1) * this.partSize;
    const blob = this.file.slice(start, start + this.partLength(n));
    for (;;) {
      try {
        const result = await this.retrying(() => {
          const url = this.links.get(n);
          if (url === undefined) {
            throw new Failure("INTERNAL", false);
          }
          return this.deps.transport.putPart({
            url,
            blob,
            signal,
            onProgress: (loaded) => {
              this.inFlight.set(n, loaded);
              this.report();
            },
          });
        }, signal);
        this.inFlight.delete(n);
        if (result.etag === null) {
          throw new Failure("UPLOAD_NO_ETAG", false);
        }
        this.etags.set(n, result.etag);
        this.deps.store.save(this.sha ?? "", this.uploadId ?? "", this.etags);
        this.report();
        return;
      } catch (error) {
        this.inFlight.delete(n);
        if (
          error instanceof TransportError &&
          (error.status === 403 || error.status === 400) &&
          this.refreshes < LINK_REFRESHES
        ) {
          this.refreshes += 1;
          await this.refreshLinks(signal);
          continue;
        }
        if (error instanceof TransportError) {
          throw new Failure("UPLOAD_NETWORK", true);
        }
        throw error;
      }
    }
  }

  private refreshLinks(signal: AbortSignal): Promise<void> {
    this.refreshing ??= (async () => {
      try {
        const upload = await this.open(signal);
        this.links = new Map(upload.parts.map((part) => [part.n, part.url]));
        await this.retrying(() => this.deps.api.getUpload(upload.upload_id), signal);
      } finally {
        this.refreshing = null;
      }
    })();
    return this.refreshing;
  }

  private async join(count: number, signal: AbortSignal): Promise<void> {
    for (let round = 0; ; round += 1) {
      const ordered = Array.from({ length: count }, (_, index) => index + 1).map((n) => ({
        n,
        etag: this.etags.get(n) ?? "",
      }));
      this.set({ phase: "joining" });
      const key = this.deps.newKey();
      try {
        const file = await this.retrying(
          () => this.deps.api.completeUpload(this.uploadId ?? "", ordered, key),
          signal,
        );
        this.deps.store.drop(this.sha ?? "");
        this.set({ phase: "done", file, bytesDone: this.file.size });
        return;
      } catch (error) {
        if (!(error instanceof ApiError)) {
          throw error;
        }
        if (error.status === 404) {
          throw new Expired();
        }
        if (error.code === "PARTS_MISSING") {
          if (round >= JOIN_ROUNDS) {
            throw new Failure("PARTS_MISSING", true);
          }
          const named = error.errors
            .map((item) => /^etags\[(\d+)\]$/.exec(item.field)?.[1])
            .flatMap((index) => (index === undefined ? [] : [ordered[Number(index)]?.n]))
            .filter((n): n is number => n !== undefined);
          const again = named.length > 0 ? named : ordered.map((entry) => entry.n);
          for (const n of again) {
            this.etags.delete(n);
          }
          this.deps.store.save(this.sha ?? "", this.uploadId ?? "", this.etags);
          this.report();
          this.set({ phase: "uploading" });
          await this.sendParts(again, signal);
          continue;
        }
        throw new Failure(error.code, !FILE_ERRORS.has(error.code) && error.status >= 500);
      }
    }
  }

  /** Runs one call with the retry rules: offline waits are free, other failures are counted. */
  private async retrying<T>(call: () => Promise<T>, signal: AbortSignal): Promise<T> {
    let failures = 0;
    for (;;) {
      if (signal.aborted) {
        throw aborted();
      }
      try {
        return await call();
      } catch (error) {
        if (isAborted(signal) || isAbort(error)) {
          throw aborted();
        }
        const kind = classify(error);
        if (kind === "other") {
          throw error;
        }
        if (kind === "rate") {
          await this.countdown(
            error instanceof ApiError ? (error.retryAfterSeconds ?? 5) : 5,
            signal,
          );
          continue;
        }
        if (kind === "network" && !this.deps.network.isOnline()) {
          const before = this.snap.phase;
          this.set({ phase: "waiting_network" });
          await this.deps.network.whenOnline(signal);
          this.set({ phase: before === "waiting_network" ? "uploading" : before });
          continue;
        }
        const wait = RETRY_WAITS_SECONDS[failures];
        failures += 1;
        if (wait === undefined) {
          throw kind === "network" || error instanceof TransportError
            ? new Failure("UPLOAD_NETWORK", true)
            : error;
        }
        await this.deps.sleep(wait * 1000 * (1 + 0.25 * this.deps.random()), signal);
      }
    }
  }

  private async countdown(seconds: number, signal: AbortSignal): Promise<void> {
    const before = this.snap.phase;
    for (let left = seconds; left > 0; left -= 1) {
      this.set({ phase: "rate_limited", retryInSeconds: left });
      await this.deps.sleep(1000, signal);
    }
    this.set({ phase: before === "rate_limited" ? "joining" : before, retryInSeconds: null });
  }
}
