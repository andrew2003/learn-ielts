import { useCallback, useEffect, useRef, useState } from "react";

import { pickMimeType } from "./mime";
import { recorderEnv } from "./recorder-env";
import type { LevelMeter, RecorderEnv, RecorderLike, StreamLike } from "./recorder-env";

export const MAX_RECORDING_MS = 30_000;
export const HIDDEN_LIMIT_MS = 30_000;
const TICK_MS = 100;

export type RecorderKind =
  | "idle"
  | "asking"
  | "recording"
  | "recorded"
  | "denied"
  | "no_device"
  | "busy"
  | "unsupported"
  | "insecure";

export function kindOfMediaError(error: unknown): RecorderKind {
  const name =
    error instanceof Error || (typeof error === "object" && error !== null)
      ? String((error as { name?: unknown }).name)
      : "";
  switch (name) {
    case "NotAllowedError":
    case "SecurityError":
    case "PermissionDeniedError":
      return "denied";
    case "NotFoundError":
    case "OverconstrainedError":
    case "DevicesNotFoundError":
      return "no_device";
    default:
      return "busy";
  }
}

export interface RecordedTake {
  blob: Blob;
  durationMs: number;
}

export function useRecorder(
  onRecorded: (take: RecordedTake) => void,
  env: RecorderEnv = recorderEnv,
) {
  const [kind, setKind] = useState<RecorderKind>("idle");
  const [elapsedMs, setElapsedMs] = useState(0);
  const [level, setLevel] = useState(0);
  const stream = useRef<StreamLike | null>(null);
  const recorder = useRef<RecorderLike | null>(null);
  const meter = useRef<LevelMeter | null>(null);
  const timers = useRef<{ limit?: number; tick?: number; hidden?: number }>({});
  const alive = useRef(true);
  const callback = useRef(onRecorded);
  callback.current = onRecorded;
  const startedAt = useRef(0);

  const release = useCallback(() => {
    const { limit, tick } = timers.current;
    if (limit !== undefined) {
      window.clearTimeout(limit);
    }
    if (tick !== undefined) {
      window.clearInterval(tick);
    }
    timers.current = {
      ...(timers.current.hidden === undefined ? {} : { hidden: timers.current.hidden }),
    };
    meter.current?.close();
    meter.current = null;
    for (const track of stream.current?.getTracks() ?? []) {
      track.stop();
    }
    stream.current = null;
    setLevel(0);
  }, []);

  const stop = useCallback(() => {
    const active = recorder.current;
    if (active === null) {
      return;
    }
    recorder.current = null;
    active.onerror = null;
    active.stop();
    release();
  }, [release]);

  const start = useCallback(async () => {
    if (!env.isSecure()) {
      setKind("insecure");
      return;
    }
    const mime = env.hasRecorder() ? pickMimeType((value) => env.isTypeSupported(value)) : null;
    if (mime === null) {
      setKind("unsupported");
      return;
    }
    setKind("asking");
    let opened: StreamLike;
    try {
      opened = await env.getUserMedia();
    } catch (error) {
      if (alive.current) {
        setKind(kindOfMediaError(error));
      }
      return;
    }
    if (!alive.current) {
      for (const track of opened.getTracks()) {
        track.stop();
      }
      return;
    }
    stream.current = opened;
    const chunks: Blob[] = [];
    let next: RecorderLike;
    try {
      next = env.createRecorder(opened, mime);
    } catch {
      release();
      setKind("unsupported");
      return;
    }
    recorder.current = next;
    next.ondataavailable = (event) => {
      if (event.data.size > 0) {
        chunks.push(event.data);
      }
    };
    next.onstop = () => {
      if (!alive.current) {
        return;
      }
      const durationMs = Math.min(MAX_RECORDING_MS, Date.now() - startedAt.current);
      callback.current({ blob: new Blob(chunks, { type: mime }), durationMs });
      setKind("recorded");
    };
    next.onerror = () => {
      recorder.current = null;
      release();
      setKind("busy");
    };
    startedAt.current = Date.now();
    setElapsedMs(0);
    meter.current = env.openMeter(opened);
    try {
      next.start();
    } catch {
      recorder.current = null;
      release();
      setKind("busy");
      return;
    }
    timers.current.tick = window.setInterval(() => {
      setElapsedMs(Math.min(MAX_RECORDING_MS, Date.now() - startedAt.current));
      setLevel(meter.current?.read() ?? 0);
    }, TICK_MS);
    timers.current.limit = window.setTimeout(stop, MAX_RECORDING_MS);
    setKind("recording");
  }, [env, release, stop]);

  const reset = useCallback(() => {
    stop();
    setKind("idle");
  }, [stop]);

  useEffect(() => {
    const onVisibility = () => {
      const { hidden } = timers.current;
      if (hidden !== undefined) {
        window.clearTimeout(hidden);
        delete timers.current.hidden;
      }
      if (document.visibilityState === "hidden") {
        timers.current.hidden = window.setTimeout(stop, HIDDEN_LIMIT_MS);
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [stop]);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      const { hidden } = timers.current;
      if (hidden !== undefined) {
        window.clearTimeout(hidden);
      }
      recorder.current?.stop();
      recorder.current = null;
      release();
    };
  }, [release]);

  return { kind, elapsedMs, level, start, stop, reset };
}
