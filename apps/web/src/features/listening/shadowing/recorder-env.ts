export interface TrackLike {
  stop: () => void;
}

export interface StreamLike {
  getTracks: () => TrackLike[];
}

export interface RecorderLike {
  ondataavailable: ((event: { data: Blob }) => void) | null;
  onstop: (() => void) | null;
  onerror: (() => void) | null;
  start: () => void;
  stop: () => void;
}

export interface LevelMeter {
  /** Loudness from 0 to 1. */
  read: () => number;
  close: () => void;
}

export interface RecorderEnv {
  isSecure: () => boolean;
  hasRecorder: () => boolean;
  isTypeSupported: (mime: string) => boolean;
  getUserMedia: () => Promise<StreamLike>;
  createRecorder: (stream: StreamLike, mime: string) => RecorderLike;
  openMeter: (stream: StreamLike) => LevelMeter | null;
}

/** The only place that touches the microphone; tests replace it with a fake. */
export const recorderEnv: RecorderEnv = {
  isSecure: () => typeof window !== "undefined" && window.isSecureContext,
  hasRecorder: () =>
    typeof MediaRecorder !== "undefined" &&
    typeof navigator !== "undefined" &&
    "mediaDevices" in navigator,
  isTypeSupported: (mime) => MediaRecorder.isTypeSupported(mime),
  getUserMedia: () => navigator.mediaDevices.getUserMedia({ audio: true }),
  createRecorder: (stream, mime) =>
    new MediaRecorder(stream as MediaStream, { mimeType: mime }) as unknown as RecorderLike,
  openMeter: (stream) => {
    if (typeof AudioContext === "undefined") {
      return null;
    }
    try {
      const context = new AudioContext();
      const source = context.createMediaStreamSource(stream as MediaStream);
      const analyser = context.createAnalyser();
      analyser.fftSize = 512;
      source.connect(analyser);
      const data = new Uint8Array(analyser.fftSize);
      return {
        read: () => {
          analyser.getByteTimeDomainData(data);
          let sum = 0;
          for (const value of data) {
            const centred = (value - 128) / 128;
            sum += centred * centred;
          }
          return Math.min(1, Math.sqrt(sum / data.length) * 3);
        },
        close: () => {
          void context.close();
        },
      };
    } catch {
      return null;
    }
  },
};
