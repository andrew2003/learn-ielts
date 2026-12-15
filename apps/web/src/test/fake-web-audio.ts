import type {
  AudioBufferLike,
  AudioContextLike,
  GainNodeLike,
  OscillatorNodeLike,
  SourceNodeLike,
} from "../features/room/audio/engine";

export interface Scheduled {
  part: number | null;
  when: number;
  offset: number;
  duration: number;
}

export class FakeBuffer implements AudioBufferLike {
  readonly duration: number;
  readonly id: number;
  constructor(id: number, duration: number) {
    this.id = id;
    this.duration = duration;
  }
}

/** A context whose clock moves only when the test says so. */
export class FakeAudioContext implements AudioContextLike {
  currentTime = 0;
  state = "suspended";
  readonly destination = { name: "destination" };
  readonly scheduled: Scheduled[] = [];
  readonly sources: FakeSource[] = [];
  readonly decoded: number[] = [];
  readonly gains: FakeGain[] = [];
  readonly oscillators: number[] = [];
  /** Seconds of audio per decoded byte length. */
  /** A context the browser will not let go on. */
  refuseResume = false;
  secondsOf: (bytes: number) => number = (bytes) => bytes;
  private readonly listeners = new Set<() => void>();
  private counter = 0;

  decodeAudioData(data: ArrayBuffer): Promise<AudioBufferLike> {
    this.counter += 1;
    this.decoded.push(data.byteLength);
    return Promise.resolve(new FakeBuffer(data.byteLength, this.secondsOf(data.byteLength)));
  }

  createBufferSource(): SourceNodeLike {
    const source = new FakeSource(this);
    this.sources.push(source);
    return source;
  }

  createGain(): GainNodeLike {
    const gain = new FakeGain();
    this.gains.push(gain);
    return gain;
  }

  createOscillator(): OscillatorNodeLike {
    this.oscillators.push(1);
    return {
      frequency: { value: 0 },
      connect: () => undefined,
      start: () => undefined,
      stop: () => undefined,
    };
  }

  resume(): Promise<void> {
    if (!this.refuseResume) {
      this.setState("running");
    }
    return Promise.resolve();
  }

  suspend(): Promise<void> {
    this.setState("suspended");
    return Promise.resolve();
  }

  close(): Promise<void> {
    this.setState("closed");
    return Promise.resolve();
  }

  /** The browser suspends the context on its own. */
  browserSuspends(): void {
    this.setState("suspended");
  }

  advance(seconds: number): void {
    if (this.state === "running") {
      this.currentTime += seconds;
    }
  }

  addEventListener(_type: "statechange", listener: () => void): void {
    this.listeners.add(listener);
  }

  removeEventListener(_type: "statechange", listener: () => void): void {
    this.listeners.delete(listener);
  }

  private setState(state: string): void {
    this.state = state;
    for (const listener of this.listeners) {
      listener();
    }
  }
}

export class FakeGain implements GainNodeLike {
  gain = { value: 1 };
  connect(): unknown {
    return undefined;
  }
}

export class FakeSource implements SourceNodeLike {
  buffer: AudioBufferLike | null = null;
  playbackRate = { value: 1 };
  started: Scheduled | null = null;
  stopped = false;
  disconnected = false;
  private readonly context: FakeAudioContext;
  constructor(context: FakeAudioContext) {
    this.context = context;
  }
  connect(): unknown {
    return undefined;
  }
  disconnect(): void {
    this.disconnected = true;
  }
  start(when = 0, offset = 0, duration = Number.POSITIVE_INFINITY): void {
    const buffer = this.buffer as FakeBuffer | null;
    this.started = { part: buffer?.id ?? null, when, offset, duration };
    this.context.scheduled.push(this.started);
  }
  stop(): void {
    this.stopped = true;
  }
}
