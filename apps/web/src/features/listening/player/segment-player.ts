import { audioEnv } from "../../import/review/audio-env";
import type { AudioLike } from "../../import/review/audio-env";

export interface PartLink {
  part: number;
  url: string;
}

export interface Segment {
  part: number;
  startMs: number;
  endMs: number;
}

export interface PlayerState {
  playing: boolean;
  part: number | null;
  positionMs: number;
  rate: number;
  loop: { a: number; b: number } | null;
  ended: boolean;
  error: boolean;
}

export interface PlayerEnv {
  createAudio: () => AudioLike;
  requestFrame: (run: () => void) => unknown;
  cancelFrame: (id: unknown) => void;
}

export const systemPlayerEnv: PlayerEnv = {
  createAudio: () => audioEnv.createAudio(),
  requestFrame: (run) =>
    typeof requestAnimationFrame === "undefined"
      ? globalThis.setTimeout(run, 16)
      : requestAnimationFrame(run),
  cancelFrame: (id) => {
    if (typeof cancelAnimationFrame === "undefined") {
      globalThis.clearTimeout(id as number);
    } else {
      cancelAnimationFrame(id as number);
    }
  },
};

const MIN_LOOP_MS = 50;

/** One audio element per part, created when first needed; plays segments and loops by position. */
export class SegmentPlayer {
  private readonly elements = new Map<number, AudioLike>();
  private readonly cleanups: (() => void)[] = [];
  private links = new Map<number, string>();
  private active: number | null = null;
  private stopAt: number | null = null;
  private frame: unknown = null;
  private disposed = false;
  private readonly listeners = new Set<(state: PlayerState) => void>();
  private snapshot: PlayerState = {
    playing: false,
    part: null,
    positionMs: 0,
    rate: 1,
    loop: null,
    ended: false,
    error: false,
  };

  constructor(
    private readonly env: PlayerEnv = systemPlayerEnv,
    private readonly onLinkError: () => void = () => undefined,
  ) {}

  get state(): PlayerState {
    return this.snapshot;
  }

  onChange(listener: (state: PlayerState) => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  load(links: PartLink[]): void {
    this.links = new Map(links.map((link) => [link.part, link.url]));
    for (const [part, element] of this.elements) {
      const url = this.links.get(part);
      if (url !== undefined && element.src !== url) {
        const resume = element.currentTime;
        element.src = url;
        element.currentTime = resume;
      }
    }
    this.update({ error: false });
  }

  async play(): Promise<void> {
    const part = this.active ?? this.firstPart();
    if (part === null) {
      return;
    }
    this.active = part;
    const element = this.element(part);
    if (element === null) {
      return;
    }
    element.playbackRate = this.snapshot.rate;
    this.update({ part, ended: false });
    try {
      await element.play();
    } catch {
      this.update({ playing: false, error: true });
      return;
    }
    this.update({ playing: true });
    this.startFrames();
  }

  pause(): void {
    if (this.active !== null) {
      this.elements.get(this.active)?.pause();
    }
    this.stopFrames();
    this.stopAt = null;
    this.update({ playing: false });
  }

  async toggle(): Promise<void> {
    if (this.snapshot.playing) {
      this.pause();
      return;
    }
    await this.play();
  }

  seek(part: number, ms: number): void {
    if (this.active !== null && this.active !== part) {
      this.elements.get(this.active)?.pause();
    }
    this.active = part;
    const element = this.element(part);
    if (element === null) {
      return;
    }
    element.currentTime = Math.max(0, ms) / 1000;
    this.update({ part, positionMs: Math.max(0, ms), ended: false });
  }

  seekBy(deltaMs: number): void {
    if (this.active === null) {
      return;
    }
    this.seek(this.active, this.positionMs() + deltaMs);
  }

  async playSegment(segment: Segment, options: { loop?: boolean } = {}): Promise<void> {
    this.seek(segment.part, segment.startMs);
    this.stopAt = segment.endMs;
    this.update({
      loop: options.loop === true ? { a: segment.startMs, b: segment.endMs } : null,
    });
    await this.play();
  }

  setRate(rate: number): void {
    for (const element of this.elements.values()) {
      element.playbackRate = rate;
    }
    this.update({ rate });
  }

  setLoop(a: number, b: number): void {
    if (b - a < MIN_LOOP_MS) {
      return;
    }
    this.stopAt = null;
    this.update({ loop: { a, b } });
  }

  clearLoop(stopAtMs?: number): void {
    if (stopAtMs !== undefined) {
      this.stopAt = stopAtMs;
    }
    this.update({ loop: null });
  }

  positionMs(): number {
    if (this.active === null) {
      return 0;
    }
    return Math.round((this.elements.get(this.active)?.currentTime ?? 0) * 1000);
  }

  /** Takes a disposed player back into use: React runs effects twice in development. */
  activate(): void {
    this.disposed = false;
  }

  dispose(): void {
    this.disposed = true;
    this.stopFrames();
    for (const element of this.elements.values()) {
      element.pause();
    }
    for (const cleanup of this.cleanups) {
      cleanup();
    }
    this.cleanups.length = 0;
    this.elements.clear();
    this.listeners.clear();
  }

  private firstPart(): number | null {
    const parts = [...this.links.keys()].sort((x, y) => x - y);
    return parts[0] ?? null;
  }

  private element(part: number): AudioLike | null {
    const existing = this.elements.get(part);
    if (existing !== undefined) {
      return existing;
    }
    const url = this.links.get(part);
    if (url === undefined || this.disposed) {
      return null;
    }
    const element = this.env.createAudio();
    element.src = url;
    element.preservesPitch = true;
    element.playbackRate = this.snapshot.rate;
    const onTime = () => {
      this.check(part);
    };
    const onEnded = () => {
      if (this.active === part) {
        const loop = this.snapshot.loop;
        if (loop !== null) {
          element.currentTime = loop.a / 1000;
          this.update({ positionMs: loop.a });
          element.play().catch(() => {
            this.update({ playing: false, error: true });
          });
          return;
        }
        this.stopFrames();
        this.update({ playing: false, ended: true, positionMs: this.positionMs() });
      }
    };
    const onError = () => {
      this.stopFrames();
      this.update({ playing: false, error: true });
      this.onLinkError();
    };
    element.addEventListener("timeupdate", onTime);
    element.addEventListener("ended", onEnded);
    element.addEventListener("error", onError);
    this.cleanups.push(() => {
      element.removeEventListener("timeupdate", onTime);
      element.removeEventListener("ended", onEnded);
      element.removeEventListener("error", onError);
    });
    this.elements.set(part, element);
    return element;
  }

  /** Loop and segment ends are decided from the position, never from a timer chain. */
  private check(part: number): void {
    if (this.active !== part) {
      return;
    }
    const element = this.elements.get(part);
    if (element === undefined) {
      return;
    }
    const position = element.currentTime * 1000;
    const loop = this.snapshot.loop;
    if (loop !== null && position >= loop.b) {
      element.currentTime = loop.a / 1000;
      this.update({ positionMs: loop.a });
      return;
    }
    if (this.stopAt !== null && position >= this.stopAt) {
      element.pause();
      this.stopAt = null;
      this.stopFrames();
      this.update({ playing: false, ended: true, positionMs: Math.round(position) });
      return;
    }
    this.update({ positionMs: Math.round(position) });
  }

  private startFrames(): void {
    if (this.frame !== null) {
      return;
    }
    const step = () => {
      this.frame = null;
      if (this.active === null || !this.snapshot.playing || this.disposed) {
        return;
      }
      this.check(this.active);
      this.frame = this.env.requestFrame(step);
    };
    this.frame = this.env.requestFrame(step);
  }

  private stopFrames(): void {
    if (this.frame !== null) {
      this.env.cancelFrame(this.frame);
      this.frame = null;
    }
  }

  private update(patch: Partial<PlayerState>): void {
    const next = { ...this.snapshot, ...patch };
    const same = (Object.keys(next) as (keyof PlayerState)[]).every((key) =>
      key === "loop"
        ? next.loop?.a === this.snapshot.loop?.a && next.loop?.b === this.snapshot.loop?.b
        : next[key] === this.snapshot[key],
    );
    if (same) {
      return;
    }
    this.snapshot = next;
    for (const listener of this.listeners) {
      listener(next);
    }
  }
}
