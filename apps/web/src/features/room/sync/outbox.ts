import type { ApiClient } from "../../../api/client";
import { ApiError, NetworkError } from "../../../api/errors";
import type { RejectedOp, ResponseOp, SaveResult } from "../../../api/practice";
import { uuidv7 } from "../../../api/uuid";
import { applyServer, makeOps, markSent, pending, reissue, unsentCountOf } from "../store/answers";
import { countDropped, rememberVersion } from "../store/meta";

export const FIRST_FLUSH_MS = 800;
export const BATCH_SIZE = 100;
const BACKOFF_MS = [1000, 2000, 4000, 8000, 16_000, 30_000] as const;
const MAX_ROUNDS = 6;

export interface OutboxStatus {
  pending: number;
  /** The last send failed because of the network or the server, and a retry is waiting. */
  failing: boolean;
}

export interface OutboxHost {
  api: Pick<ApiClient, "saveAttemptResponses" | "syncAttempts">;
  userId: string;
  attemptId: string;
  token: () => string | null;
  /** Device time corrected by the offset, in milliseconds. */
  clientNow: () => number;
  /** Learns the server time again and returns the corrected device time. */
  resyncClock: () => Promise<number>;
  onLeaseLost: () => void;
  onClosed: () => void;
  onAdopted: (questionIds: string[]) => void;
  /** The server froze a revealed question; its stored value replaced the typed one. */
  onFrozen?: () => void;
  onDropped: (count: number) => void;
  onFixable: (code: string) => void;
  onStatus: (status: OutboxStatus) => void;
}

export interface FlushOptions {
  keepalive?: boolean;
}

export class Outbox {
  private running: Promise<void> | null = null;
  private again: FlushOptions | null = null;
  private stopped = false;
  private detached = false;
  private failing = false;
  private attempts = 0;
  private firstTimer: ReturnType<typeof setTimeout> | null = null;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly host: OutboxHost;

  constructor(host: OutboxHost) {
    this.host = host;
  }

  /** Called after an answer was written to the device. */
  async noted(): Promise<void> {
    await this.report();
    this.schedule();
  }

  /** The first send comes 800 ms after the first change. */
  schedule(): void {
    if (this.stopped || this.detached || this.firstTimer !== null || this.retryTimer !== null) {
      return;
    }
    this.firstTimer = setTimeout(() => {
      this.firstTimer = null;
      void this.flush();
    }, FIRST_FLUSH_MS);
  }

  /** Makes operations of questions the learner changed and sends everything waiting. */
  flush(options: FlushOptions = {}): Promise<void> {
    if (this.stopped || this.detached) {
      return Promise.resolve();
    }
    this.clearTimers();
    if (this.running !== null) {
      this.again = { ...this.again, ...options };
      return this.running;
    }
    const run = this.loop(options).finally(() => {
      this.running = null;
      const next = this.again;
      this.again = null;
      if (next !== null && !this.stopped && !this.detached && this.retryTimer === null) {
        void this.flush(next);
      }
    });
    this.running = run;
    return run;
  }

  /** Resolves when no send is running. */
  async idle(): Promise<void> {
    while (this.running !== null) {
      await this.running.catch(() => undefined);
    }
  }

  /** The room is on screen: sending may run. React can mount, unmount and mount again. */
  attach(): void {
    this.detached = false;
  }

  /** The room left the screen: nothing is sent or scheduled any more. */
  detach(): void {
    this.detached = true;
    this.clearTimers();
  }

  stop(): void {
    this.stopped = true;
    this.clearTimers();
  }

  /** After a claim: sends again with the new token. */
  resume(): Promise<void> {
    this.stopped = false;
    this.failing = false;
    this.attempts = 0;
    return this.flush();
  }

  /** The network came back: try now. */
  retryNow(): Promise<void> {
    this.attempts = 0;
    return this.flush();
  }

  /** A room that left the screen hears nothing: its state no longer exists. */
  async report(): Promise<void> {
    const unsent = await unsentCountOf(this.host.userId, this.host.attemptId);
    if (this.detached) {
      return;
    }
    this.host.onStatus({ pending: unsent, failing: this.failing });
  }

  private clearTimers(): void {
    if (this.firstTimer !== null) {
      clearTimeout(this.firstTimer);
      this.firstTimer = null;
    }
    if (this.retryTimer !== null) {
      clearTimeout(this.retryTimer);
      this.retryTimer = null;
    }
  }

  private retryLater(error: unknown): void {
    this.failing = true;
    const base = BACKOFF_MS[Math.min(this.attempts, BACKOFF_MS.length - 1)] ?? 30_000;
    this.attempts += 1;
    const asked = error instanceof ApiError ? (error.retryAfterSeconds ?? 0) * 1000 : 0;
    const jitter = 0.9 + Math.random() * 0.2;
    const delay = Math.max(Math.round(base * jitter), asked);
    this.clearTimers();
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      void this.flush();
    }, delay);
  }

  private async loop(options: FlushOptions): Promise<void> {
    const { userId, attemptId } = this.host;
    for (let round = 0; round < MAX_ROUNDS; round += 1) {
      await makeOps(userId, attemptId);
      const waiting = await pending(userId, attemptId);
      const token = this.host.token();
      if (waiting.length === 0 || token === null) {
        this.failing = this.failing && waiting.length > 0;
        await this.report();
        return;
      }
      const batch = waiting.slice(0, BATCH_SIZE);
      let result: SaveResult;
      try {
        result = await this.host.api.saveAttemptResponses(
          attemptId,
          { lease_token: token, ops: batch },
          uuidv7(),
          options.keepalive === true ? { keepalive: true } : undefined,
        );
      } catch (error) {
        await this.fail(error);
        return;
      }
      this.failing = false;
      this.attempts = 0;
      await this.settle(batch, result);
      await this.report();
      if (waiting.length <= batch.length && (await pending(userId, attemptId)).length === 0) {
        return;
      }
    }
  }

  private async fail(error: unknown): Promise<void> {
    if (error instanceof ApiError && error.status === 409) {
      if (error.code === "ATTEMPT_LEASE_LOST") {
        this.stop();
        this.host.onLeaseLost();
        return;
      }
      if (error.code === "ALREADY_SUBMITTED") {
        this.stop();
        this.host.onClosed();
        return;
      }
    }
    if (
      error instanceof NetworkError ||
      (error instanceof ApiError && (error.status >= 500 || error.status === 429))
    ) {
      this.retryLater(error);
      await this.report();
      return;
    }
    if (error instanceof ApiError) {
      this.host.onFixable(error.code);
    }
    await this.report();
  }

  private async settle(batch: readonly ResponseOp[], result: SaveResult): Promise<void> {
    const { userId, attemptId } = this.host;
    await markSent(userId, attemptId, result.applied);
    await rememberVersion(userId, attemptId, result.version);
    const byId = new Map(batch.map((op) => [op.op_id, op]));
    const adopted: string[] = [];
    let dropped = 0;
    let frozen = false;
    for (const rejected of result.rejected) {
      const op = byId.get(rejected.op_id);
      if (op === undefined) {
        continue;
      }
      switch (rejected.reason) {
        case "STALE":
        case "SEQ_CONFLICT":
          await markSent(userId, attemptId, [op.op_id]);
          adopted.push(...(await this.adopt(rejected)));
          break;
        case "FUTURE_TIMESTAMP": {
          let now = this.host.clientNow();
          try {
            now = await this.host.resyncClock();
          } catch {
            /* The estimate of the last reply stays. */
          }
          const own = Date.parse(op.client_ts);
          await reissue(userId, attemptId, op, new Date(Math.min(own, now - 1000)).toISOString());
          break;
        }
        case "UNKNOWN_QUESTION":
        case "INVALID_VALUE":
          await markSent(userId, attemptId, [op.op_id]);
          dropped += 1;
          break;
        case "REVEALED":
          await markSent(userId, attemptId, [op.op_id]);
          await this.adopt(rejected);
          frozen = true;
          break;
      }
    }
    if (frozen) {
      this.host.onFrozen?.();
    }
    if (adopted.length > 0) {
      this.host.onAdopted(adopted);
    }
    if (dropped > 0) {
      await countDropped(userId, attemptId, dropped);
      this.host.onDropped(dropped);
    }
  }

  private async adopt(rejected: RejectedOp): Promise<string[]> {
    if (rejected.current === undefined) {
      return [];
    }
    return applyServer(this.host.userId, this.host.attemptId, [rejected.current], "adopt");
  }
}

export interface SyncOutcome {
  status: "ok" | "already_submitted" | "not_found" | "failed";
}

/** The displaced tab pushes what it still holds without a token, then the room closes. */
export async function syncUnsent(
  api: Pick<ApiClient, "syncAttempts">,
  userId: string,
  attemptId: string,
): Promise<SyncOutcome> {
  await makeOps(userId, attemptId);
  const ops = await pending(userId, attemptId);
  if (ops.length === 0) {
    return { status: "ok" };
  }
  try {
    const result = await api.syncAttempts([{ attempt_id: attemptId, ops }], uuidv7());
    const item = result.items.find((entry) => entry.attempt_id === attemptId);
    if (item === undefined) {
      return { status: "failed" };
    }
    if (item.status === "ok") {
      await markSent(userId, attemptId, item.applied);
      for (const rejected of item.rejected) {
        await markSent(userId, attemptId, [rejected.op_id]);
        if (rejected.current !== undefined) {
          await applyServer(userId, attemptId, [rejected.current], "adopt");
        }
      }
    }
    return { status: item.status };
  } catch {
    return { status: "failed" };
  }
}
