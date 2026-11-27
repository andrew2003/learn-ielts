import { audioEnv } from "../features/import/review/audio-env";
import type { AudioEnv, AudioLike } from "../features/import/review/audio-env";

export class FakeAudio implements AudioLike {
  src = "";
  currentTime = 0;
  playbackRate = 1;
  preservesPitch = false;
  paused = true;
  duration = Number.NaN;
  readonly sources: string[] = [];
  private readonly listeners = new Map<string, Set<() => void>>();

  play = (): Promise<void> => {
    this.paused = false;
    return Promise.resolve();
  };

  pause = (): void => {
    this.paused = true;
  };

  addEventListener = (type: string, listener: () => void): void => {
    const set = this.listeners.get(type) ?? new Set();
    set.add(listener);
    this.listeners.set(type, set);
  };

  removeEventListener = (type: string, listener: () => void): void => {
    this.listeners.get(type)?.delete(listener);
  };

  emit(type: string): void {
    for (const listener of this.listeners.get(type) ?? []) {
      listener();
    }
  }

  /** Move the playhead by seconds, as playing would, and tell the player. */
  tick(seconds: number): void {
    this.currentTime += seconds;
    this.emit("timeupdate");
  }

  at(seconds: number): void {
    this.currentTime = seconds;
    this.emit("timeupdate");
  }
}

export interface FakeAudioControl {
  elements: FakeAudio[];
  fetched: string[];
  /** Samples the fake decoder returns. */
  samples: Float32Array;
  restore: () => void;
}

let installed: FakeAudioControl | null = null;

/** The fakes a test has installed, or new ones when it has not. */
export function ensureFakeAudio(): FakeAudioControl {
  return installed ?? installFakeAudio();
}

/** Replace the browser audio with fakes until `restore` is called. */
export function installFakeAudio(): FakeAudioControl {
  installed?.restore();
  const saved: AudioEnv = { ...audioEnv };
  const control: FakeAudioControl = {
    elements: [],
    fetched: [],
    samples: Float32Array.from({ length: 800 }, (_, i) => Math.sin(i / 8)),
    restore: () => {
      Object.assign(audioEnv, saved);
      installed = null;
    },
  };
  audioEnv.createAudio = () => {
    const element = new FakeAudio();
    control.elements.push(element);
    return element;
  };
  audioEnv.fetchAudio = (url) => {
    control.fetched.push(url);
    return Promise.resolve(new Response(new Uint8Array(16)));
  };
  audioEnv.decode = () => Promise.resolve(control.samples);
  installed = control;
  return control;
}
