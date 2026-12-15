import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useApi } from "../../../api/context";
import { uuidv7 } from "../../../api/uuid";
import type { AttemptContent } from "../../../api/practice";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import type { RoomHandle } from "../useRoom";
import { WebAudioExam, audioEngineEnv } from "./engine";
import { buildTimeline, partIndexAt } from "./plan";
import type { Timeline } from "./plan";
import { preloadAll, preloadPart } from "./preload";
import type { PreloadCode, PreloadDeps } from "./preload";
import { evictAudio, getAudio } from "./store";
import type { PartLoad } from "./types";

const VOLUME_KEY = "learn-ielts:room-volume";

function readVolume(): number {
  try {
    const stored = Number(localStorage.getItem(VOLUME_KEY));
    return Number.isFinite(stored) && stored > 0 && stored <= 1 ? stored : 1;
  } catch {
    return 1;
  }
}

export interface RoomAudio {
  timeline: Timeline;
  parts: Record<number, PartLoad>;
  allReady: boolean;
  /** The first part that is not ready, for the reason shown under the Start button. */
  firstMissing: { part: number; percent: number } | null;
  retry: (part: number) => void;
  volume: number;
  setVolume: (volume: number) => void;
  soundConfirmed: boolean;
  confirmSound: () => void;
  playTestSound: () => void;
  playing: boolean;
  ended: boolean;
  stuck: boolean;
  unsupported: boolean;
  starting: boolean;
  /** The server did not accept the start of the exam; the learner may press Start again. */
  startFailed: boolean;
  start: () => Promise<void>;
  continueExam: () => Promise<void>;
  resumeSound: () => Promise<void>;
  positionMs: () => number | undefined;
  /** The part that plays now, from the audio clock. */
  playingPart: () => number | null;
  /** Practice only: the bar's controls. Exam attempts never call them. */
  practice: PracticeAudio;
}

export interface PracticeAudio {
  rate: number;
  loop: { a: number | null; b: number | null };
  /** The playhead in media milliseconds, playing or not. */
  position: () => number;
  toggle: () => Promise<void>;
  seekBy: (deltaMs: number) => Promise<void>;
  setRate: (rate: number) => Promise<void>;
  markA: () => void;
  markB: () => void;
  clearLoop: () => void;
}

const ACTIVE = new Set(["sound_check", "exam", "review", "interrupted", "practice"]);
/** The room left the exam or the event never reached the server: nothing to report. */
const QUIET = new Set(["ATTEMPT_LEASE_LOST", "ALREADY_SUBMITTED", "STOPPED", "NO_LEASE"]);
const SILENT_PHASES = new Set(["lost", "closed"]);

export function useRoomAudio(room: RoomHandle, content: AttemptContent | null): RoomAudio {
  const api = useApi();
  const online = useOnlineStatus();
  const timeline = useMemo(() => buildTimeline(content?.audio ?? []), [content]);
  const [parts, setParts] = useState<Record<number, PartLoad>>({});
  const [volume, setVolumeState] = useState(readVolume);
  const [soundConfirmed, setSoundConfirmed] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [ended, setEnded] = useState(false);
  const [stuck, setStuck] = useState(false);
  const [unsupported, setUnsupported] = useState(false);
  const [starting, setStarting] = useState(false);
  const [startFailed, setStartFailed] = useState(false);
  const engineRef = useRef<WebAudioExam | null>(null);
  const playingRef = useRef(false);
  const interruptedRef = useRef(false);
  const endedRef = useRef(false);
  const volumeRef = useRef(volume);
  volumeRef.current = volume;
  const roomRef = useRef(room);
  roomRef.current = room;
  const enabled = room.hasToken && ACTIVE.has(room.phase);
  const userId = room.userId;

  // A new controller for every mount (React may mount, unmount and mount again in development).
  const controller = useRef(new AbortController());
  useEffect(() => {
    controller.current = new AbortController();
    const mounted = controller.current;
    return () => {
      mounted.abort();
    };
  }, []);
  const deps = useMemo<PreloadDeps>(
    () => ({
      userId,
      get signal() {
        return controller.current.signal;
      },
      createLinks: (ids) =>
        api.createMediaLinks(
          ids.map((id) => ({ type: "audio", id })),
          uuidv7(),
        ),
    }),
    [api, userId],
  );

  const mark = useCallback((part: number, load: PartLoad) => {
    setParts((old) => ({ ...old, [part]: load }));
  }, []);

  const report = useCallback(
    (part: number, state: { percent: number } | { code: PreloadCode } | "ready") => {
      if (state === "ready") {
        mark(part, { status: "ready" });
      } else if ("code" in state) {
        mark(part, { status: "failed", code: state.code });
      } else {
        mark(part, { status: "loading", percent: state.percent });
      }
    },
    [mark],
  );

  // Preload every part once the room can hold a lease.
  const timelineKey = timeline.parts.map((p) => `${p.mediaId}:${p.sha256}`).join(",");
  useEffect(() => {
    if (!enabled || timeline.parts.length === 0) {
      return;
    }
    void evictAudio(Date.now(), {}, new Set(timeline.parts.map((p) => p.sha256)));
    setParts((old) => {
      const next = { ...old };
      for (const plan of timeline.parts) {
        next[plan.part] ??= { status: "waiting" };
      }
      return next;
    });
    void preloadAll(deps, timeline.parts, report);
  }, [enabled, timelineKey, deps, report]);

  // The network is back: repeat the parts that failed because of it.
  const partsRef = useRef(parts);
  partsRef.current = parts;
  useEffect(() => {
    if (!online || !enabled) {
      return;
    }
    const again = timeline.parts.filter((plan) => {
      const load = partsRef.current[plan.part];
      return load?.status === "failed" && load.code === "AUDIO_NETWORK";
    });
    if (again.length > 0) {
      void preloadAll(deps, again, report);
    }
  }, [online, enabled, timeline, deps, report]);

  const retry = useCallback(
    (part: number) => {
      const plan = timeline.parts.find((p) => p.part === part);
      if (plan === undefined) {
        return;
      }
      mark(part, { status: "loading", percent: 0 });
      void preloadPart(deps, plan, (percent) => {
        mark(part, { status: "loading", percent });
      }).then(
        () => {
          mark(part, { status: "ready" });
        },
        (error: unknown) => {
          const code =
            error instanceof Error && error.name === "PreloadError"
              ? error.message
              : "AUDIO_NETWORK";
          mark(part, { status: "failed", code });
        },
      );
    },
    [timeline, deps, mark],
  );

  const ensureEngine = useCallback((): WebAudioExam | null => {
    if (engineRef.current !== null) {
      return engineRef.current;
    }
    try {
      const engine = new WebAudioExam(audioEngineEnv.createContext(), timeline, async (plan) => {
        const bytes = await getAudio(userId, plan.sha256);
        if (bytes === null) {
          throw new Error("AUDIO_MISSING");
        }
        return bytes;
      });
      engine.setVolume(volumeRef.current);
      engine.onEnded(() => {
        playingRef.current = false;
        setPlaying(false);
        setEnded(true);
        if (roomRef.current.mode === "exam" && !endedRef.current) {
          endedRef.current = true;
          void roomRef.current.sendEvent("audio_ended");
        }
      });
      engine.onStateChange((state) => {
        if (!playingRef.current || interruptedRef.current) {
          return;
        }
        if (state === "suspended") {
          void engine.resume().then(() => {
            if (engine.contextState() !== "running") {
              setStuck(true);
            }
          });
        } else if (state === "running") {
          setStuck(false);
        }
      });
      engineRef.current = engine;
      return engine;
    } catch {
      setUnsupported(true);
      return null;
    }
  }, [timeline, userId]);

  useEffect(
    () => () => {
      engineRef.current?.dispose();
      engineRef.current = null;
    },
    [],
  );

  const { setAudioPos } = room;
  useEffect(() => {
    setAudioPos(() => (playingRef.current ? engineRef.current?.positionMs() : undefined));
  }, [setAudioPos]);

  // A room that lost the lease or closed goes silent; another device may be playing now.
  // An interruption freezes the audio clock; the return resumes it at the same place.
  const { phase } = room;
  useEffect(() => {
    const engine = engineRef.current;
    if (engine === null) {
      return;
    }
    if (SILENT_PHASES.has(phase)) {
      engine.stop();
      playingRef.current = false;
      interruptedRef.current = false;
      setPlaying(false);
      setStuck(false);
      return;
    }
    if (!playingRef.current) {
      return;
    }
    if (phase === "interrupted" && !interruptedRef.current) {
      interruptedRef.current = true;
      void engine.suspend();
    } else if (phase === "exam" && interruptedRef.current) {
      interruptedRef.current = false;
      void engine.resume();
    }
  }, [phase]);

  const begin = useCallback(async (fromMs: number) => {
    const engine = engineRef.current;
    if (engine === null) {
      return;
    }
    endedRef.current = false;
    setEnded(false);
    await engine.start(fromMs);
    if (SILENT_PHASES.has(roomRef.current.phase)) {
      engine.stop();
      return;
    }
    playingRef.current = true;
    setPlaying(true);
  }, []);

  const start = useCallback(async () => {
    const engine = ensureEngine();
    if (engine === null) {
      return;
    }
    setStarting(true);
    setStartFailed(false);
    const unlocked = engine.resume();
    try {
      await unlocked;
      for (const type of ["sound_check_passed", "audio_ready"] as const) {
        const outcome = await roomRef.current.sendEvent(type);
        if (!outcome.accepted && QUIET.has(outcome.code)) {
          return;
        }
      }
      const started = await roomRef.current.sendEvent("exam_started");
      if (started.accepted && started.state === "listening") {
        await begin(roomRef.current.audioPosMs ?? 0);
      } else if (started.accepted || !QUIET.has(started.code)) {
        setStartFailed(true);
      }
    } finally {
      setStarting(false);
    }
  }, [ensureEngine, begin]);

  const continueExam = useCallback(async () => {
    const engine = ensureEngine();
    if (engine === null) {
      return;
    }
    setStarting(true);
    const unlocked = engine.resume();
    try {
      await unlocked;
      await begin(roomRef.current.audioPosMs ?? 0);
    } finally {
      setStarting(false);
    }
  }, [ensureEngine, begin]);

  const resumeSound = useCallback(async () => {
    const engine = engineRef.current;
    if (engine === null) {
      return;
    }
    await engine.resume();
    if (engine.contextState() === "running") {
      setStuck(false);
    }
  }, []);

  const setVolume = useCallback((next: number) => {
    setVolumeState(next);
    engineRef.current?.setVolume(next);
    try {
      localStorage.setItem(VOLUME_KEY, String(next));
    } catch {
      /* The volume is a convenience. */
    }
  }, []);

  const playTestSound = useCallback(() => {
    void ensureEngine()?.playTestSound();
  }, [ensureEngine]);

  const [rate, setRateState] = useState(1);
  const [loop, setLoopState] = useState<{ a: number | null; b: number | null }>({
    a: null,
    b: null,
  });
  const practice = useMemo<PracticeAudio>(() => {
    const position = () => engineRef.current?.positionMs() ?? 0;
    const apply = (next: { a: number | null; b: number | null }) => {
      setLoopState(next);
      if (next.a !== null && next.b !== null && next.b > next.a) {
        engineRef.current?.setLoop(next.a, next.b);
      } else {
        engineRef.current?.clearLoop();
      }
    };
    return {
      rate,
      loop,
      position,
      toggle: async () => {
        const engine = ensureEngine();
        if (engine === null) {
          return;
        }
        if (playingRef.current) {
          engine.stop();
          playingRef.current = false;
          setPlaying(false);
          return;
        }
        setStarting(true);
        try {
          await engine.resume();
          await begin(engine.positionMs());
        } finally {
          setStarting(false);
        }
      },
      seekBy: async (deltaMs) => {
        const engine = ensureEngine();
        await engine?.seek(engine.positionMs() + deltaMs);
      },
      setRate: async (next) => {
        setRateState(next);
        await ensureEngine()?.setRate(next);
      },
      markA: () => {
        const at = Math.round(position());
        apply({ a: at, b: loop.b !== null && loop.b > at ? loop.b : null });
      },
      markB: () => {
        const at = Math.round(position());
        apply({ a: loop.a, b: at });
      },
      clearLoop: () => {
        apply({ a: null, b: null });
      },
    };
  }, [rate, loop, ensureEngine, begin]);

  const firstMissing = useMemo(() => {
    for (const plan of timeline.parts) {
      const load = parts[plan.part];
      if (load?.status !== "ready") {
        return { part: plan.part, percent: load?.status === "loading" ? load.percent : 0 };
      }
    }
    return null;
  }, [timeline, parts]);

  return {
    timeline,
    parts,
    allReady: timeline.parts.length > 0 && firstMissing === null,
    firstMissing,
    retry,
    volume,
    setVolume,
    soundConfirmed,
    confirmSound: () => {
      setSoundConfirmed(true);
    },
    playTestSound,
    playing,
    ended,
    stuck,
    unsupported,
    starting,
    startFailed,
    start,
    continueExam,
    resumeSound,
    positionMs: () => (playingRef.current ? engineRef.current?.positionMs() : undefined),
    playingPart: () => {
      const position = engineRef.current?.positionMs();
      return playingRef.current && position !== undefined
        ? (timeline.parts[partIndexAt(timeline, position)]?.part ?? null)
        : null;
    },
    practice,
  };
}
