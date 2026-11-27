import type { PlaybackPlan } from "../../../api/content";
import { systemClock } from "./audio-env";
import type { AudioLike, Clock } from "./audio-env";
import { playToSource, sourceToPlay } from "./playback";

export const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2] as const;
export const POLL_MS = 50;
export const SILENCE_TICK_MS = 100;

export interface PartSource {
  fileId: string;
  durationMs: number | null;
}

export type PlayerMode = "main" | "trial" | "evidence";

export interface PlayerState {
  playing: boolean;
  /** Where the learner is, on the play timeline of the saved plan. */
  playMs: number;
  /** The same place on the source timeline. */
  sourceMs: number;
  mode: PlayerMode;
  rate: number;
}

interface Temp {
  mode: Exclude<PlayerMode, "main">;
  mainPlayMs: number;
  landingSourceMs: number | null;
}

export interface PlayerOptions {
  createAudio: () => AudioLike;
  /** Called when the element cannot play a link: the link may have died. */
  onLinkFailed: () => void;
  clock?: Clock;
}

const EMPTY_PLAN: PlaybackPlan = { source_duration_ms: 0, play_duration_ms: 0, segments: [] };

/** Plays one part: the files laid end to end, following a plan of audio and silence segments. */
export class PartPlayer {
  private audio: AudioLike | null = null;
  private sources: PartSource[] = [];
  private urls = new Map<string, string>();
  private mainPlan: PlaybackPlan = EMPTY_PLAN;
  private plan: PlaybackPlan = EMPTY_PLAN;
  private playMs = 0;
  private playing = false;
  private rate = 1;
  private temp: Temp | null = null;
  private current: { segment: number } | null = null;
  private silence: { timer: unknown; tick: unknown; fromMs: number; startedAt: number } | null =
    null;
  private poller: unknown = null;
  private readonly listeners = new Set<() => void>();
  private snapshot: PlayerState;
  private readonly clock: Clock;
  private readonly wake = () => {
    this.poll();
  };
  private readonly fail = () => {
    this.options.onLinkFailed();
  };
  private readonly meta = () => {
    this.readDurations();
  };

  constructor(private readonly options: PlayerOptions) {
    this.clock = options.clock ?? systemClock;
    this.snapshot = this.compute();
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): PlayerState => this.snapshot;

  configure(sources: PartSource[], plan: PlaybackPlan): void {
    this.sources = sources;
    this.mainPlan = plan;
    if (this.temp === null) {
      this.plan = plan;
      this.playMs = Math.min(this.playMs, plan.play_duration_ms);
    }
    this.publish();
  }

  setUrls(urls: ReadonlyMap<string, string>): void {
    const position = this.currentSourceMs();
    const changed = this.sources.some(
      (source) => this.urls.get(source.fileId) !== urls.get(source.fileId),
    );
    this.urls = new Map(urls);
    if (!changed) {
      return;
    }
    if (this.audio === null) {
      this.align();
      return;
    }
    if (this.playing && this.current !== null) {
      this.resumeAt(position);
    } else if (!this.playing) {
      this.align();
    }
  }

  setRate(rate: number): void {
    const silent = this.silence !== null;
    if (silent) {
      this.playMs = this.silencePosition();
      this.clearSilence();
    }
    this.rate = rate;
    if (this.audio !== null) {
      this.audio.playbackRate = rate;
    }
    if (silent && this.playing) {
      this.run();
    }
    this.publish();
  }

  play(): void {
    if (this.playMs >= this.plan.play_duration_ms) {
      this.playMs = 0;
    }
    this.run();
  }

  pause(): void {
    if (this.silence !== null) {
      this.playMs = this.silencePosition();
    } else if (this.playing && this.audio !== null) {
      this.playMs = this.audioPlayMs() ?? this.playMs;
    }
    this.halt();
    this.publish();
  }

  /** Stops a trial or an evidence run and goes back to where the learner was. */
  stop(): void {
    this.halt();
    if (this.temp !== null) {
      this.endTemp(false);
    }
    this.publish();
  }

  seek(playMs: number): void {
    const wasPlaying = this.playing && this.temp === null;
    this.halt();
    if (this.temp !== null) {
      this.endTemp(false);
    }
    this.playMs = Math.max(0, Math.min(playMs, this.plan.play_duration_ms));
    if (wasPlaying) {
      this.run();
    } else {
      this.align();
    }
    this.publish();
  }

  /** Plays a plan once without saving anything; at the end the learner lands on `landingSourceMs`, or goes back. */
  playTemp(plan: PlaybackPlan, mode: "trial" | "evidence", landingSourceMs: number | null): void {
    if (this.temp === null) {
      this.pause();
    } else {
      this.halt();
    }
    const mainPlayMs = this.temp?.mainPlayMs ?? this.playMs;
    this.temp = { mode, mainPlayMs, landingSourceMs };
    this.plan = plan;
    this.playMs = 0;
    this.run();
  }

  dispose(): void {
    this.halt();
    this.detach();
    this.listeners.clear();
  }

  private detach(): void {
    if (this.audio !== null) {
      this.audio.removeEventListener("timeupdate", this.wake);
      this.audio.removeEventListener("ended", this.wake);
      this.audio.removeEventListener("error", this.fail);
      this.audio.removeEventListener("loadedmetadata", this.meta);
      this.audio = null;
    }
  }

  private element(): AudioLike {
    if (this.audio === null) {
      const audio = this.options.createAudio();
      audio.preservesPitch = true;
      audio.playbackRate = this.rate;
      audio.addEventListener("timeupdate", this.wake);
      audio.addEventListener("ended", this.wake);
      audio.addEventListener("error", this.fail);
      audio.addEventListener("loadedmetadata", this.meta);
      this.audio = audio;
    }
    return this.audio;
  }

  private durations(): number[] {
    const known = this.sources.reduce((sum, source) => sum + (source.durationMs ?? 0), 0);
    const unknown = this.sources.filter((source) => source.durationMs === null).length;
    const share =
      unknown === 0 ? 0 : Math.max(0, (this.mainPlan.source_duration_ms - known) / unknown);
    return this.sources.map((source) => source.durationMs ?? share);
  }

  private readDurations(): void {
    const audio = this.audio;
    if (audio === null || !Number.isFinite(audio.duration)) {
      return;
    }
    const index = this.fileIndexOfUrl(audio.src);
    const source = this.sources[index];
    if (source !== undefined && source.durationMs === null) {
      this.sources = this.sources.map((entry, at) =>
        at === index ? { ...entry, durationMs: Math.round(audio.duration * 1000) } : entry,
      );
    }
  }

  private fileIndexOfUrl(url: string): number {
    return this.sources.findIndex((source) => this.urls.get(source.fileId) === url);
  }

  private fileAt(sourceMs: number): {
    index: number;
    offsetMs: number;
    startMs: number;
    endMs: number;
  } {
    const lengths = this.durations();
    let start = 0;
    for (const [index, length] of lengths.entries()) {
      const end = start + length;
      if (sourceMs < end || index === lengths.length - 1) {
        return { index, offsetMs: Math.max(0, sourceMs - start), startMs: start, endMs: end };
      }
      start = end;
    }
    return { index: 0, offsetMs: sourceMs, startMs: 0, endMs: 0 };
  }

  private segmentAt(playMs: number): number {
    return this.plan.segments.findIndex(
      (segment) =>
        playMs >= segment.play_start_ms && playMs < segment.play_start_ms + segment.duration_ms,
    );
  }

  private currentSourceMs(): number {
    if (this.audio !== null && this.current !== null && this.playing) {
      const file = this.fileIndexOfUrl(this.audio.src);
      if (file >= 0) {
        return this.fileStart(file) + this.audio.currentTime * 1000;
      }
    }
    return playToSource(this.plan, this.playMs);
  }

  private fileStart(index: number): number {
    return this.durations()
      .slice(0, index)
      .reduce((sum, length) => sum + length, 0);
  }

  private audioPlayMs(): number | null {
    const segment = this.current === null ? undefined : this.plan.segments[this.current.segment];
    if (segment === undefined || segment.kind !== "audio" || this.audio === null) {
      return null;
    }
    const file = this.fileIndexOfUrl(this.audio.src);
    if (file < 0) {
      return null;
    }
    const source = this.fileStart(file) + this.audio.currentTime * 1000;
    return segment.play_start_ms + Math.max(0, source - (segment.source_start_ms ?? 0));
  }

  /** Put the element at the learner's place without playing. */
  private align(): void {
    const index = this.segmentAt(this.playMs);
    const segment = this.plan.segments[index];
    if (segment === undefined || segment.kind !== "audio") {
      return;
    }
    const source = (segment.source_start_ms ?? 0) + (this.playMs - segment.play_start_ms);
    this.load(source);
  }

  private load(sourceMs: number): boolean {
    const target = this.fileAt(sourceMs);
    const fileId = this.sources[target.index]?.fileId;
    const url = fileId === undefined ? undefined : this.urls.get(fileId);
    if (url === undefined) {
      return false;
    }
    const audio = this.element();
    if (audio.src !== url) {
      audio.src = url;
    }
    audio.currentTime = target.offsetMs / 1000;
    return true;
  }

  private resumeAt(sourceMs: number): void {
    if (this.load(sourceMs)) {
      void this.start();
    }
  }

  private async start(): Promise<void> {
    try {
      await this.element().play();
    } catch {
      this.options.onLinkFailed();
    }
  }

  private run(): void {
    this.clearSilence();
    this.clearPoller();
    this.playing = true;
    const index = this.segmentAt(this.playMs);
    const segment = this.plan.segments[index];
    if (segment === undefined) {
      this.finish();
      return;
    }
    this.current = { segment: index };
    if (segment.kind === "silence") {
      this.audio?.pause();
      this.startSilence(segment.play_start_ms + segment.duration_ms);
      this.publish();
      return;
    }
    const source = (segment.source_start_ms ?? 0) + (this.playMs - segment.play_start_ms);
    if (this.load(source)) {
      this.element().playbackRate = this.rate;
      void this.start();
    } else {
      this.options.onLinkFailed();
    }
    this.poller = this.clock.setInterval(this.wake, POLL_MS);
    this.publish();
  }

  private startSilence(endMs: number): void {
    const fromMs = this.playMs;
    const startedAt = this.clock.now();
    const timer = this.clock.setTimeout(
      () => {
        this.silence = null;
        this.playMs = endMs;
        this.advance();
      },
      Math.max(0, (endMs - fromMs) / this.rate),
    );
    const tick = this.clock.setInterval(() => {
      this.playMs = this.silencePosition();
      this.publish();
    }, SILENCE_TICK_MS);
    this.silence = { timer, tick, fromMs, startedAt };
  }

  private silencePosition(): number {
    const silence = this.silence;
    if (silence === null) {
      return this.playMs;
    }
    const segment = this.plan.segments[this.current?.segment ?? 0];
    const end = segment === undefined ? this.playMs : segment.play_start_ms + segment.duration_ms;
    return Math.min(end, silence.fromMs + (this.clock.now() - silence.startedAt) * this.rate);
  }

  private clearSilence(): void {
    if (this.silence !== null) {
      this.clock.clearTimeout(this.silence.timer);
      this.clock.clearInterval(this.silence.tick);
      this.silence = null;
    }
  }

  private clearPoller(): void {
    if (this.poller !== null) {
      this.clock.clearInterval(this.poller);
      this.poller = null;
    }
  }

  private halt(): void {
    this.clearSilence();
    this.clearPoller();
    this.playing = false;
    this.audio?.pause();
  }

  private advance(): void {
    const next = this.segmentAt(this.playMs);
    if (next < 0) {
      this.finish();
    } else {
      this.run();
    }
  }

  private finish(): void {
    this.halt();
    this.playMs = this.plan.play_duration_ms;
    if (this.temp !== null) {
      this.endTemp(true);
    }
    this.publish();
  }

  private endTemp(natural: boolean): void {
    const temp = this.temp;
    if (temp === null) {
      return;
    }
    this.temp = null;
    this.plan = this.mainPlan;
    const landed =
      natural && temp.landingSourceMs !== null
        ? sourceToPlay(this.mainPlan, temp.landingSourceMs)
        : null;
    this.playMs = landed ?? temp.mainPlayMs;
    this.align();
  }

  /** Reads the element: moves to the next segment or file when the current one has been played. */
  private poll(): void {
    const audio = this.audio;
    if (!this.playing || audio === null || this.current === null || this.silence !== null) {
      return;
    }
    const segment = this.plan.segments[this.current.segment];
    if (segment?.kind !== "audio") {
      return;
    }
    const file = this.fileIndexOfUrl(audio.src);
    if (file < 0) {
      return;
    }
    const start = this.fileStart(file);
    const source = start + audio.currentTime * 1000;
    const segmentEnd = segment.source_end_ms ?? 0;
    const fileEnd = start + (this.durations()[file] ?? 0);
    if (source >= segmentEnd) {
      this.playMs = segment.play_start_ms + segment.duration_ms;
      this.advance();
      return;
    }
    if (source >= fileEnd && file + 1 < this.sources.length) {
      this.load(fileEnd);
      void this.start();
    }
    this.playMs = segment.play_start_ms + Math.max(0, source - (segment.source_start_ms ?? 0));
    this.publish();
  }

  private compute(): PlayerState {
    const sourceMs = playToSource(this.plan, this.playMs);
    const shown =
      this.temp === null
        ? this.playMs
        : (sourceToPlay(this.mainPlan, sourceMs) ?? this.temp.mainPlayMs);
    return {
      playing: this.playing,
      playMs: shown,
      sourceMs,
      mode: this.temp?.mode ?? "main",
      rate: this.rate,
    };
  }

  private publish(): void {
    const next = this.compute();
    const same =
      next.playing === this.snapshot.playing &&
      next.playMs === this.snapshot.playMs &&
      next.sourceMs === this.snapshot.sourceMs &&
      next.mode === this.snapshot.mode &&
      next.rate === this.snapshot.rate;
    if (same) {
      return;
    }
    this.snapshot = next;
    for (const listener of this.listeners) {
      listener();
    }
  }
}
