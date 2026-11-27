import type { ApiClient } from "../../../api/client";
import { ApiError, NetworkError } from "../../../api/errors";
import { uuidv7 } from "../../../api/uuid";
import { markSaved, readAnnotations, setBaseVersion } from "./store";

export const SEND_PAUSE_MS = 800;
const BACKOFF_MS = [1000, 2000, 4000, 8000, 16_000, 30_000] as const;
const MAX_ROUNDS = 6;

export interface AnnotationHost {
  api: Pick<ApiClient, "putAttemptAnnotations" | "getAttemptAnnotations">;
  userId: string;
  attemptId: string;
  token: () => string | null;
  onLeaseLost: () => void;
  onClosed: () => void;
  onFixable: (code: string) => void;
}

/** Sends the whole list after a quiet moment; the local list always wins over the server's. */
export class AnnotationSync {
  private running: Promise<void> | null = null;
  private again = false;
  private stopped = false;
  private detached = false;
  private blocked = false;
  private attempts = 0;
  private pauseTimer: ReturnType<typeof setTimeout> | null = null;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly host: AnnotationHost;

  constructor(host: AnnotationHost) {
    this.host = host;
  }

  /** The learner changed the list: send it after 800 ms of quiet. */
  changed(): void {
    this.blocked = false;
    if (this.stopped || this.detached) {
      return;
    }
    if (this.pauseTimer !== null) {
      clearTimeout(this.pauseTimer);
    }
    this.pauseTimer = setTimeout(() => {
      this.pauseTimer = null;
      void this.flush();
    }, SEND_PAUSE_MS);
  }

  flush(options: { keepalive?: boolean } = {}): Promise<void> {
    if (this.stopped || this.detached || this.blocked) {
      return Promise.resolve();
    }
    this.clearTimers();
    if (this.running !== null) {
      this.again = true;
      return this.running;
    }
    const run = this.loop(options.keepalive === true).finally(() => {
      this.running = null;
      if (this.again && !this.stopped && !this.detached && this.retryTimer === null) {
        this.again = false;
        void this.flush();
      }
    });
    this.running = run;
    return run;
  }

  attach(): void {
    this.detached = false;
  }

  detach(): void {
    this.detached = true;
    this.clearTimers();
  }

  /** After a claim: the new token may send again. */
  resume(): Promise<void> {
    this.stopped = false;
    this.blocked = false;
    this.attempts = 0;
    return this.flush();
  }

  retryNow(): Promise<void> {
    this.attempts = 0;
    return this.flush();
  }

  private clearTimers(): void {
    if (this.pauseTimer !== null) {
      clearTimeout(this.pauseTimer);
      this.pauseTimer = null;
    }
    if (this.retryTimer !== null) {
      clearTimeout(this.retryTimer);
      this.retryTimer = null;
    }
  }

  private retryLater(error: unknown): void {
    const base = BACKOFF_MS[Math.min(this.attempts, BACKOFF_MS.length - 1)] ?? 30_000;
    this.attempts += 1;
    const asked = error instanceof ApiError ? (error.retryAfterSeconds ?? 0) * 1000 : 0;
    const delay = Math.max(Math.round(base * (0.9 + Math.random() * 0.2)), asked);
    this.clearTimers();
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      void this.flush();
    }, delay);
  }

  private async loop(keepalive: boolean): Promise<void> {
    const { api, userId, attemptId } = this.host;
    for (let round = 0; round < MAX_ROUNDS; round += 1) {
      const stored = await readAnnotations(userId, attemptId);
      const token = this.host.token();
      if (stored === null || !stored.dirty || token === null) {
        return;
      }
      try {
        const saved = await api.putAttemptAnnotations(
          attemptId,
          { lease_token: token, version: stored.base_version, items: stored.items },
          uuidv7(),
          keepalive ? { keepalive: true } : undefined,
        );
        this.attempts = 0;
        const after = await markSaved(userId, attemptId, stored.rev, saved.version);
        if (!after.dirty) {
          return;
        }
      } catch (error) {
        if (error instanceof ApiError && error.status === 412) {
          try {
            const fresh = await api.getAttemptAnnotations(attemptId);
            await setBaseVersion(userId, attemptId, fresh.version);
            continue;
          } catch (readError) {
            this.fail(readError);
            return;
          }
        }
        this.fail(error);
        return;
      }
    }
  }

  private fail(error: unknown): void {
    if (error instanceof ApiError && error.status === 409) {
      if (error.code === "ATTEMPT_LEASE_LOST") {
        this.stopped = true;
        this.host.onLeaseLost();
        return;
      }
      if (error.code === "ALREADY_SUBMITTED") {
        this.stopped = true;
        this.host.onClosed();
        return;
      }
    }
    if (
      error instanceof NetworkError ||
      (error instanceof ApiError && (error.status >= 500 || error.status === 429))
    ) {
      this.retryLater(error);
      return;
    }
    if (error instanceof ApiError) {
      this.blocked = true;
      this.host.onFixable(error.code);
    }
  }
}
