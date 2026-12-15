import { recorderEnv } from "../features/listening/shadowing/recorder-env";
import type {
  LevelMeter,
  RecorderEnv,
  RecorderLike,
  StreamLike,
  TrackLike,
} from "../features/listening/shadowing/recorder-env";

export class FakeTrack implements TrackLike {
  stops = 0;
  stop = (): void => {
    this.stops += 1;
  };
}

export class FakeStream implements StreamLike {
  readonly tracks = [new FakeTrack()];
  getTracks = (): TrackLike[] => this.tracks;
}

export class FakeRecorder implements RecorderLike {
  ondataavailable: ((event: { data: Blob }) => void) | null = null;
  onstop: (() => void) | null = null;
  onerror: (() => void) | null = null;
  started = false;
  stopped = false;
  constructor(
    readonly stream: StreamLike,
    readonly mime: string,
  ) {}
  start = (): void => {
    this.started = true;
  };
  stop = (): void => {
    this.stopped = true;
    this.ondataavailable?.({ data: new Blob([new Uint8Array(8)], { type: this.mime }) });
    this.onstop?.();
  };
  fail(): void {
    this.onerror?.();
  }
}

export interface FakeMicrophone {
  streams: FakeStream[];
  recorders: FakeRecorder[];
  /** Name of the error `getUserMedia` rejects with, or null to allow. */
  failWith: string | null;
  secure: boolean;
  supported: boolean;
  /** Mime types the browser can record. */
  types: string[];
  asked: number;
  /** Holds the permission prompt until `allow` is called. */
  hold: boolean;
  allow: () => void;
  trackStops: () => number;
  restore: () => void;
}

export function installFakeMicrophone(): FakeMicrophone {
  const saved: RecorderEnv = { ...recorderEnv };
  let release: (() => void) | null = null;
  const control: FakeMicrophone = {
    streams: [],
    recorders: [],
    failWith: null,
    secure: true,
    supported: true,
    types: ["audio/webm;codecs=opus", "audio/webm"],
    asked: 0,
    hold: false,
    allow: () => {
      release?.();
    },
    trackStops: () =>
      control.streams.reduce(
        (sum, stream) => sum + stream.tracks.reduce((s, track) => s + track.stops, 0),
        0,
      ),
    restore: () => {
      Object.assign(recorderEnv, saved);
    },
  };
  const meter: LevelMeter = { read: () => 0.5, close: () => undefined };
  Object.assign(recorderEnv, {
    isSecure: () => control.secure,
    hasRecorder: () => control.supported,
    isTypeSupported: (mime: string) => control.types.includes(mime),
    getUserMedia: async () => {
      control.asked += 1;
      if (control.hold) {
        await new Promise<void>((resolve) => {
          release = resolve;
        });
      }
      if (control.failWith !== null) {
        const error = new Error("fake");
        error.name = control.failWith;
        throw error;
      }
      const stream = new FakeStream();
      control.streams.push(stream);
      return stream;
    },
    createRecorder: (stream: StreamLike, mime: string) => {
      const recorder = new FakeRecorder(stream, mime);
      control.recorders.push(recorder);
      return recorder;
    },
    openMeter: () => meter,
  } satisfies RecorderEnv);
  return control;
}
