/** The part of an audio element the player uses; tests give a fake one. */
export interface AudioLike {
  src: string;
  currentTime: number;
  playbackRate: number;
  preservesPitch: boolean;
  readonly paused: boolean;
  readonly duration: number;
  play: () => Promise<void>;
  pause: () => void;
  addEventListener: (type: string, listener: () => void) => void;
  removeEventListener: (type: string, listener: () => void) => void;
}

export interface AudioEnv {
  createAudio: () => AudioLike;
  fetchAudio: (url: string, signal: AbortSignal) => Promise<Response>;
  /** One channel of samples. */
  decode: (data: ArrayBuffer) => Promise<ArrayLike<number>>;
}

export const audioEnv: AudioEnv = {
  createAudio: () => new Audio(),
  fetchAudio: (url, signal) => fetch(url, { signal, credentials: "omit" }),
  decode: async (data) => {
    if (typeof OfflineAudioContext === "undefined") {
      throw new Error("Audio decoding is not available.");
    }
    const context = new OfflineAudioContext(1, 1, 22_050);
    const buffer = await context.decodeAudioData(data);
    return buffer.getChannelData(0);
  },
};

export interface Clock {
  setTimeout: (run: () => void, ms: number) => unknown;
  clearTimeout: (id: unknown) => void;
  setInterval: (run: () => void, ms: number) => unknown;
  clearInterval: (id: unknown) => void;
  now: () => number;
}

/** Each call looks the global up again, so a test that fakes the timers is obeyed. */
export const systemClock: Clock = {
  setTimeout: (run, ms) => globalThis.setTimeout(run, ms),
  clearTimeout: (id) => {
    globalThis.clearTimeout(id as number);
  },
  setInterval: (run, ms) => globalThis.setInterval(run, ms),
  clearInterval: (id) => {
    globalThis.clearInterval(id as number);
  },
  now: () => Date.now(),
};
