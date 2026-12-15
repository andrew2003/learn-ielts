import { partIndexAt } from "./plan";
import type { PartPlan, PlanSegment, Timeline } from "./plan";

export interface AudioBufferLike {
  readonly duration: number;
}

export interface SourceNodeLike {
  buffer: AudioBufferLike | null;
  playbackRate?: { value: number };
  connect: (destination: unknown) => unknown;
  disconnect: () => void;
  start: (when?: number, offset?: number, duration?: number) => void;
  stop: (when?: number) => void;
}

export interface GainNodeLike {
  gain: { value: number };
  connect: (destination: unknown) => unknown;
}

export interface OscillatorNodeLike {
  frequency: { value: number };
  connect: (destination: unknown) => unknown;
  start: (when?: number) => void;
  stop: (when?: number) => void;
}

/** The part of `AudioContext` the room uses; tests fake it. */
export interface AudioContextLike {
  readonly currentTime: number;
  readonly state: string;
  readonly destination: unknown;
  decodeAudioData: (data: ArrayBuffer) => Promise<AudioBufferLike>;
  createBufferSource: () => SourceNodeLike;
  createGain: () => GainNodeLike;
  createOscillator: () => OscillatorNodeLike;
  resume: () => Promise<void>;
  suspend: () => Promise<void>;
  close: () => Promise<void>;
  addEventListener: (type: "statechange", listener: () => void) => void;
  removeEventListener: (type: "statechange", listener: () => void) => void;
}

export const audioEngineEnv: { createContext: () => AudioContextLike } = {
  createContext: () => new AudioContext() as unknown as AudioContextLike,
};

export interface ExamAudio {
  /** Decodes one part so that it is ready to be scheduled. */
  load: (part: number) => Promise<void>;
  start: (fromMs: number) => Promise<void>;
  /** Practice only: move the playhead; keeps playing when it was playing. */
  seek: (ms: number) => Promise<void>;
  /** Practice only: change the speed; the position stays where it is. */
  setRate: (rate: number) => Promise<void>;
  suspend: () => Promise<void>;
  resume: () => Promise<void>;
  positionMs: () => number;
  onEnded: (callback: () => void) => void;
  onStateChange: (callback: (state: string) => void) => void;
  stop: () => void;
  setVolume: (volume: number) => void;
  playTestSound: () => Promise<void>;
  contextState: () => string;
  /** Parts whose decoded samples are in memory now. */
  decodedParts: () => number[];
}

const TICK_MS = 250;
/** Checked while a loop is set, so the end of the loop is heard within this many milliseconds. */
const LOOP_TICK_MS = 25;
const START_DELAY_S = 0.1;

/** Plays the parts joined on the audio clock: nothing is scheduled with a timer, so nothing drifts. */
export class WebAudioExam implements ExamAudio {
  private readonly context: AudioContextLike;
  private readonly timeline: Timeline;
  private readonly readBytes: (part: PartPlan) => Promise<ArrayBuffer>;
  private readonly master: GainNodeLike;
  private readonly buffers = new Map<number, AudioBufferLike>();
  private readonly decoding = new Map<number, Promise<AudioBufferLike>>();
  private readonly sources = new Map<number, SourceNodeLike[]>();
  private endedCallback: (() => void) | null = null;
  private stateCallback: ((state: string) => void) | null = null;
  private ticker: ReturnType<typeof setInterval> | null = null;
  private baseMs = 0;
  private baseTime = 0;
  private scheduledUpTo = -1;
  private nextStart = 0;
  private running = false;
  private finished = false;
  private rate = 1;
  private loop: { a: number; b: number } | null = null;
  private loopTicker: ReturnType<typeof setInterval> | null = null;
  private chain: Promise<void> = Promise.resolve();
  private readonly onState = () => {
    this.stateCallback?.(this.context.state);
  };

  constructor(
    context: AudioContextLike,
    timeline: Timeline,
    readBytes: (part: PartPlan) => Promise<ArrayBuffer>,
  ) {
    this.context = context;
    this.timeline = timeline;
    this.readBytes = readBytes;
    this.master = context.createGain();
    this.master.connect(context.destination);
    context.addEventListener("statechange", this.onState);
  }

  load(part: number): Promise<void> {
    const plan = this.timeline.parts.find((p) => p.part === part);
    if (plan === undefined) {
      return Promise.reject(new Error("PART_UNKNOWN"));
    }
    return this.decode(plan.index).then(() => undefined);
  }

  private decode(index: number): Promise<AudioBufferLike> {
    const have = this.buffers.get(index);
    if (have !== undefined) {
      return Promise.resolve(have);
    }
    const pending = this.decoding.get(index);
    if (pending !== undefined) {
      return pending;
    }
    const plan = this.timeline.parts[index];
    if (plan === undefined) {
      return Promise.reject(new Error("PART_UNKNOWN"));
    }
    const job = this.readBytes(plan)
      .then((bytes) => this.context.decodeAudioData(bytes.slice(0)))
      .then((buffer) => {
        this.buffers.set(index, buffer);
        return buffer;
      })
      .finally(() => {
        this.decoding.delete(index);
      });
    this.decoding.set(index, job);
    return job;
  }

  async start(fromMs: number, keepBuffers = false): Promise<void> {
    this.halt(keepBuffers);
    this.finished = false;
    const from = Math.min(Math.max(fromMs, 0), this.timeline.totalMs);
    const index = partIndexAt(this.timeline, from);
    await this.context.resume();
    await this.decode(index);
    this.baseMs = from;
    this.baseTime = this.context.currentTime + START_DELAY_S;
    this.scheduledUpTo = index - 1;
    this.nextStart = this.baseTime;
    this.running = true;
    await this.scheduleAhead(index, from);
    this.ticker = setInterval(() => {
      this.tick();
    }, TICK_MS);
    this.watchLoop();
  }

  async seek(ms: number): Promise<void> {
    const to = Math.min(Math.max(ms, 0), this.timeline.totalMs);
    if (this.running) {
      await this.start(to, true);
      return;
    }
    this.baseMs = to;
    this.finished = false;
  }

  async setRate(rate: number): Promise<void> {
    const at = this.positionMs();
    this.rate = rate;
    if (this.running) {
      await this.start(at, true);
    }
  }

  /** Keeps playing between `a` and `b` (media milliseconds) until the loop is cleared. */
  setLoop(a: number, b: number): void {
    this.loop = b > a ? { a, b } : null;
    this.watchLoop();
  }

  clearLoop(): void {
    this.loop = null;
    this.watchLoop();
  }

  private watchLoop(): void {
    if (this.loopTicker !== null) {
      clearInterval(this.loopTicker);
      this.loopTicker = null;
    }
    if (this.loop === null || !this.running) {
      return;
    }
    this.loopTicker = setInterval(() => {
      const loop = this.loop;
      if (loop !== null && this.running && this.positionMs() >= loop.b) {
        void this.seek(loop.a);
      }
    }, LOOP_TICK_MS);
  }

  private isRunning(): boolean {
    return this.running;
  }

  private scheduleAhead(current: number, fromMs = -1): Promise<void> {
    this.chain = this.chain.then(async () => {
      while (
        this.running &&
        this.scheduledUpTo + 1 < this.timeline.parts.length &&
        this.scheduledUpTo + 1 <= current + 1
      ) {
        const next = this.scheduledUpTo + 1;
        const buffer = await this.decode(next);
        const plan = this.timeline.parts[next];
        if (plan === undefined || !this.isRunning()) {
          return;
        }
        const skip = fromMs >= plan.startMs && fromMs < plan.endMs ? fromMs - plan.startMs : 0;
        this.schedulePart(plan, buffer, skip);
        this.scheduledUpTo = next;
      }
    });
    return this.chain;
  }

  private schedulePart(plan: PartPlan, buffer: AudioBufferLike, skipMs: number): void {
    const origin = this.nextStart - skipMs / 1000 / this.rate;
    const nodes: SourceNodeLike[] = [];
    for (const segment of plan.segments) {
      const node = this.scheduleSegment(segment, buffer, origin, skipMs);
      if (node !== null) {
        nodes.push(node);
      }
    }
    this.sources.set(plan.index, nodes);
    this.nextStart = origin + plan.durationMs / 1000 / this.rate;
  }

  private scheduleSegment(
    segment: PlanSegment,
    buffer: AudioBufferLike,
    origin: number,
    skipMs: number,
  ): SourceNodeLike | null {
    if (segment.kind === "silence") {
      return null;
    }
    const end = segment.play_start_ms + segment.duration_ms;
    if (end <= skipMs) {
      return null;
    }
    const cut = Math.max(skipMs - segment.play_start_ms, 0);
    const node = this.context.createBufferSource();
    node.buffer = buffer;
    if (this.rate !== 1 && node.playbackRate !== undefined) {
      node.playbackRate.value = this.rate;
    }
    node.connect(this.master);
    node.start(
      origin + (segment.play_start_ms + cut) / 1000 / this.rate,
      (segment.source_start_ms + cut) / 1000,
      (segment.duration_ms - cut) / 1000,
    );
    return node;
  }

  private tick(): void {
    if (!this.running) {
      return;
    }
    const position = this.positionMs();
    if (position >= this.timeline.totalMs) {
      this.finish();
      return;
    }
    const current = partIndexAt(this.timeline, position);
    for (const index of [...this.buffers.keys()]) {
      if (index < current) {
        this.release(index);
      }
    }
    void this.scheduleAhead(current);
  }

  private release(index: number): void {
    this.buffers.delete(index);
    for (const node of this.sources.get(index) ?? []) {
      node.disconnect();
      node.buffer = null;
    }
    this.sources.delete(index);
  }

  private finish(): void {
    if (this.finished) {
      return;
    }
    this.finished = true;
    this.stop();
    this.endedCallback?.();
  }

  async suspend(): Promise<void> {
    await this.context.suspend();
  }

  async resume(): Promise<void> {
    await this.context.resume();
  }

  positionMs(): number {
    if (!this.running) {
      return this.finished ? this.timeline.totalMs : this.baseMs;
    }
    const elapsed = Math.max(this.context.currentTime - this.baseTime, 0) * 1000 * this.rate;
    return Math.min(this.baseMs + elapsed, this.timeline.totalMs);
  }

  onEnded(callback: () => void): void {
    this.endedCallback = callback;
  }

  onStateChange(callback: (state: string) => void): void {
    this.stateCallback = callback;
  }

  stop(): void {
    this.halt(false);
  }

  private halt(keepBuffers: boolean): void {
    const at = this.running ? this.positionMs() : this.baseMs;
    this.running = false;
    this.baseMs = at;
    if (this.ticker !== null) {
      clearInterval(this.ticker);
      this.ticker = null;
    }
    if (this.loopTicker !== null) {
      clearInterval(this.loopTicker);
      this.loopTicker = null;
    }
    for (const index of [...this.sources.keys()]) {
      for (const node of this.sources.get(index) ?? []) {
        try {
          node.stop();
        } catch {
          /* A node that never started cannot be stopped. */
        }
      }
      if (keepBuffers) {
        for (const node of this.sources.get(index) ?? []) {
          node.disconnect();
          node.buffer = null;
        }
        this.sources.delete(index);
      } else {
        this.release(index);
      }
    }
    if (!keepBuffers) {
      this.buffers.clear();
    }
  }

  dispose(): void {
    this.stop();
    this.context.removeEventListener("statechange", this.onState);
    void this.context.close();
  }

  setVolume(volume: number): void {
    this.master.gain.value = Math.min(Math.max(volume, 0), 1);
  }

  contextState(): string {
    return this.context.state;
  }

  decodedParts(): number[] {
    return [...this.buffers.keys()].map((index) => this.timeline.parts[index]?.part ?? 0).sort();
  }

  /** A short rising tone made by the browser, so the sound check needs no file. */
  async playTestSound(): Promise<void> {
    await this.context.resume();
    const oscillator = this.context.createOscillator();
    const gain = this.context.createGain();
    oscillator.frequency.value = 440;
    gain.gain.value = 0.25;
    oscillator.connect(gain);
    gain.connect(this.master);
    const now = this.context.currentTime;
    oscillator.start(now);
    oscillator.stop(now + 0.6);
  }
}
