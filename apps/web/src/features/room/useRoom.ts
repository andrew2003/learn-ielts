import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
} from "react";
import { useBlocker, useNavigate } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import type {
  AttemptContent,
  AttemptEventType,
  AttemptState,
  HeartbeatResult,
  PracticeInfo,
  ResponseValue,
} from "../../api/practice";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { describeDevice } from "../auth/device-info";
import { useExamLock } from "../offline/use-exam-lock";
import { remainingOf } from "./clock";
import type { ClockBase } from "./clock";
import { derivePhase, initialState, isClosedState, roomReducer } from "./room-state";
import type { RoomPhase } from "./room-state";
import { Outbox, syncUnsent } from "./sync/outbox";
import type { OutboxStatus } from "./sync/outbox";
import { applyServer, makeOps, markSent, pending, readAnswers, setAnswer } from "./store/answers";
import { isDegraded, onDegraded } from "./store/db";
import { clearLease, readLease, writeLease } from "./store/lease";
import { raiseSeq, setOffset, takeEventSeq } from "./store/meta";
import { useHeartbeat } from "./useHeartbeat";
import { useReveal } from "./practice/use-reveal";
import type { RevealHandle } from "./practice/use-reveal";
import { useAnnotations } from "./annotations/useAnnotations";
import type { AnnotationsHandle } from "./annotations/useAnnotations";

export const ANSWER_PAUSE_MS = 600;
export const POLL_MS = 3000;
const EVENT_RETRY_MS = 2000;
export const TIMEOUT_RETRY_MS = 3000;
const FINAL_OPS_MAX = 100;

export type SubmitState = "idle" | "sending" | "failed";
/** `retry`: the network or the server did not answer; `system`: the server refused the submit. */
export type SubmitProblem = "retry" | "system" | null;

export interface Announcement {
  id: number;
  key: "answerUpdated" | "clock10" | "clock5" | "clock1" | "clock30s";
  count?: number;
}

export interface Reply {
  state?: AttemptState;
  server_time?: string;
  remaining_ms?: number | undefined;
  audio_pos_ms?: number | undefined;
  lease?: { device_name: string; last_seen_at: string };
  flags?: string[];
  interruptions?: { count: number; total_ms: number };
}

/** What the server made of an exam event. `STOPPED` and `NO_LEASE` never reached it. */
export type EventOutcome =
  { accepted: true; state: AttemptState } | { accepted: false; code: string };

export interface RoomHandle {
  attemptId: string;
  userId: string;
  phase: RoomPhase;
  serverState: AttemptState | null;
  notFound: boolean;
  loadError: unknown;
  retryLoad: () => void;
  content: AttemptContent | null;
  contentError: unknown;
  values: Record<string, ResponseValue>;
  readOnly: boolean;
  online: boolean;
  pendingCount: number;
  sendFailing: boolean;
  degraded: boolean;
  droppedNotice: number;
  fixableCode: string | null;
  holder: { deviceName: string; lastSeenAt: string } | null;
  clock: ClockBase | null;
  audioPosMs: number | null;
  claiming: boolean;
  claimError: unknown;
  flags: string[];
  interruptions: { count: number; total_ms: number } | null;
  announcement: Announcement | null;
  timeUp: boolean;
  answer: (questionId: string, value: ResponseValue) => void;
  commit: (questionId: string) => void;
  commitAll: () => void;
  claim: () => Promise<void>;
  sendAndLeave: () => Promise<boolean>;
  exit: () => Promise<void>;
  exitAsked: boolean;
  askExit: (open: boolean) => void;
  sendEvent: (type: AttemptEventType) => Promise<EventOutcome>;
  setAudioPos: (read: () => number | undefined) => void;
  announce: (key: Announcement["key"], count?: number) => void;
  applyReply: (reply: Reply) => void;
  hasToken: boolean;
  leaving: boolean;
  annotations: AnnotationsHandle;
  submit: (reason: "user" | "timeout") => Promise<void>;
  submitState: SubmitState;
  submitProblem: SubmitProblem;
  /** Where the room goes once the server closed the attempt for good. */
  resultPath: string | null;
  mode: "exam" | "practice";
  /** What the server said about the practice settings and the questions it revealed; `null` in an exam. */
  practice: PracticeInfo | null;
  reveal: RevealHandle;
}

export function useRoom(attemptId: string, userId: string): RoomHandle {
  const api = useApi();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const online = useOnlineStatus();
  const [state, dispatch] = useReducer(roomReducer, initialState);
  const [values, setValues] = useState<Record<string, ResponseValue>>({});
  const [outStatus, setOutStatus] = useState<OutboxStatus>({ pending: 0, failing: false });
  const [dropped, setDropped] = useState(0);
  const [fixable, setFixable] = useState<string | null>(null);
  const [degraded, setDegraded] = useState(isDegraded());
  const [announcement, setAnnouncement] = useState<Announcement | null>(null);
  const [exitAsked, setExitAsked] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const tokenRef = useRef<string | null>(null);
  const offsetRef = useRef(0);
  const audioPosRef = useRef<() => number | undefined>(() => undefined);
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const counter = useRef(0);
  const leavingRef = useRef(false);
  /** Writes to the device run one after the other, so a flush never overtakes the last keystroke. */
  const writes = useRef<Promise<unknown>>(Promise.resolve());
  const stateRef = useRef(state);
  stateRef.current = state;
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const revealRef = useRef<RevealHandle | null>(null);
  const status = useQuery({
    queryKey: ["attempt", attemptId],
    queryFn: () => api.getAttempt(attemptId),
    staleTime: Number.POSITIVE_INFINITY,
    refetchOnWindowFocus: false,
  });
  const contentQuery = useQuery({
    queryKey: ["attempt-content", attemptId],
    queryFn: () => api.getAttemptContent(attemptId),
    staleTime: Number.POSITIVE_INFINITY,
    refetchOnWindowFocus: false,
    enabled: status.isSuccess,
  });

  const announce = useCallback((key: Announcement["key"], count?: number) => {
    counter.current += 1;
    setAnnouncement({ id: counter.current, key, ...(count === undefined ? {} : { count }) });
  }, []);

  const applyReply = useCallback(
    (reply: Reply) => {
      if (reply.server_time !== undefined) {
        const offset = Date.parse(reply.server_time) - Date.now();
        if (Number.isFinite(offset)) {
          offsetRef.current = offset;
          void setOffset(userId, attemptId, offset);
        }
      }
      dispatch({
        type: "reply",
        ...(reply.state === undefined ? {} : { state: reply.state }),
        remainingMs: reply.remaining_ms,
        audioPosMs: reply.audio_pos_ms,
        ...(reply.flags === undefined ? {} : { flags: reply.flags }),
        ...(reply.interruptions === undefined ? {} : { interruptions: reply.interruptions }),
        clockKnown: reply.server_time !== undefined,
        ...(reply.lease === undefined
          ? {}
          : {
              holder: {
                deviceName: reply.lease.device_name,
                lastSeenAt: reply.lease.last_seen_at,
              },
            }),
      });
    },
    [attemptId, userId],
  );

  /** The server says the attempt is over: close the room, then learn how it ended. */
  const markClosed = useCallback(() => {
    dispatch({ type: "closed" });
    api.getAttempt(attemptId).then(applyReply, () => undefined);
  }, [api, attemptId, applyReply]);

  const reloadValues = useCallback(async () => {
    setValues(await readAnswers(userId, attemptId));
  }, [attemptId, userId]);

  const outbox = useMemo(
    () =>
      new Outbox({
        api,
        userId,
        attemptId,
        token: () => tokenRef.current,
        clientNow: () => Date.now() + offsetRef.current,
        resyncClock: async () => {
          const fresh = await api.getAttempt(attemptId);
          applyReply(fresh);
          return Date.now() + offsetRef.current;
        },
        onLeaseLost: () => {
          dispatch({ type: "lost" });
        },
        onClosed: markClosed,
        onAdopted: (ids) => {
          void reloadValues();
          announce("answerUpdated", ids.length);
        },
        onDropped: (count) => {
          setDropped((n) => n + count);
        },
        onFixable: (code) => {
          setFixable(code);
        },
        onStatus: setOutStatus,
        onFrozen: () => {
          void reloadValues();
          api.getAttempt(attemptId).then(
            (fresh) => {
              revealRef.current?.adopt(fresh.practice?.revealed ?? []);
            },
            () => undefined,
          );
        },
      }),
    [api, userId, attemptId, applyReply, reloadValues, announce, markClosed],
  );

  // The first load of the attempt: status, the tab's lease and what the device already holds.
  const statusData = status.data;
  useEffect(() => {
    if (statusData === undefined) {
      return;
    }
    const stored = readLease(userId, attemptId);
    tokenRef.current = stored;
    dispatch({ type: "token", token: stored });
    applyReply(statusData);
    revealRef.current?.adopt(statusData.practice?.revealed ?? []);
    // Answers typed while the device was still being read stay on screen.
    void readAnswers(userId, attemptId).then((onDevice) => {
      setValues((typed) => ({ ...onDevice, ...typed }));
      if (stored !== null && !isClosedState(statusData.state)) {
        return outbox.flush();
      }
      return undefined;
    });
  }, [statusData, userId, attemptId, applyReply, outbox]);

  useEffect(
    () =>
      onDegraded(() => {
        setDegraded(true);
      }),
    [],
  );

  useEffect(() => {
    outbox.attach();
    const pauses = timers.current;
    return () => {
      outbox.detach();
      for (const timer of pauses.values()) {
        clearTimeout(timer);
      }
      pauses.clear();
    };
  }, [outbox]);

  useExamLock(
    userId,
    attemptId,
    statusData?.mode === "exam" && state.loaded,
    isClosedState(state.serverState),
    state.clock,
  );

  const phase = derivePhase(state);
  const holding = state.token !== null && !state.lost && !state.closed;
  const annotations = useAnnotations({
    api,
    userId,
    attemptId,
    token: () => tokenRef.current,
    writable: holding,
    onLeaseLost: () => {
      dispatch({ type: "lost" });
    },
    onClosed: markClosed,
    onFixable: (code) => {
      setFixable(code);
    },
  });
  const {
    flushNow: sendAnnotationsNow,
    adopt: adoptAnnotations,
    resume: resumeAnnotations,
  } = annotations;

  const commit = useCallback(
    (questionId: string) => {
      const timer = timers.current.get(questionId);
      if (timer !== undefined) {
        clearTimeout(timer);
        timers.current.delete(questionId);
      }
      void writes.current.then(() =>
        makeOps(userId, attemptId, [questionId]).then(() => outbox.noted()),
      );
    },
    [userId, attemptId, outbox],
  );

  const commitAll = useCallback(() => {
    for (const timer of timers.current.values()) {
      clearTimeout(timer);
    }
    timers.current.clear();
    void writes.current.then(() => outbox.flush());
  }, [outbox]);

  const reveal = useReveal({
    api,
    attemptId,
    token: () => tokenRef.current,
    online,
    flush: async () => {
      commitAll();
      await writes.current;
      await outbox.flush();
      await outbox.idle();
    },
    onLeaseLost: () => {
      dispatch({ type: "lost" });
    },
    onClosed: markClosed,
  });
  revealRef.current = reveal;

  const answer = useCallback(
    (questionId: string, value: ResponseValue) => {
      setValues((old) => ({ ...old, [questionId]: value }));
      const ts = new Date(Date.now() + offsetRef.current).toISOString();
      writes.current = writes.current
        .then(() => setAnswer(userId, attemptId, questionId, value, ts))
        .then(() => outbox.report())
        .catch(() => undefined);
      const old = timers.current.get(questionId);
      if (old !== undefined) {
        clearTimeout(old);
      }
      timers.current.set(
        questionId,
        setTimeout(() => {
          timers.current.delete(questionId);
          commit(questionId);
        }, ANSWER_PAUSE_MS),
      );
    },
    [userId, attemptId, outbox, commit],
  );

  // Flush on tab hide, page hide and when the network returns.
  // Layout effects: the listeners go in the commit that shows a lost room, and this one stays before the leave call.
  useLayoutEffect(() => {
    if (!holding) {
      return undefined;
    }
    const onHide = () => {
      if (document.visibilityState === "hidden") {
        commitAll();
      }
    };
    const onPageHide = () => {
      for (const timer of timers.current.values()) {
        clearTimeout(timer);
      }
      timers.current.clear();
      void outbox.flush({ keepalive: true });
      sendAnnotationsNow();
    };
    document.addEventListener("visibilitychange", onHide);
    window.addEventListener("pagehide", onPageHide);
    return () => {
      document.removeEventListener("visibilitychange", onHide);
      window.removeEventListener("pagehide", onPageHide);
    };
  }, [holding, outbox, commitAll, sendAnnotationsNow]);

  // Closing the page tells the server the learner left; a tab switch never does.
  const leavesOnClose =
    holding &&
    (phase === "exam" || phase === "review" || phase === "interrupted" || phase === "practice");
  useLayoutEffect(() => {
    if (!leavesOnClose) {
      return undefined;
    }
    const onClose = (event: PageTransitionEvent) => {
      const token = tokenRef.current;
      if (event.persisted || token === null || leavingRef.current) {
        return;
      }
      void api.leaveAttempt(attemptId, token, uuidv7(), { keepalive: true }).catch(() => undefined);
    };
    window.addEventListener("pagehide", onClose);
    return () => {
      window.removeEventListener("pagehide", onClose);
    };
  }, [leavesOnClose, api, attemptId]);

  useEffect(() => {
    if (holding && online) {
      void outbox.retryNow();
    }
  }, [holding, online, outbox]);

  useHeartbeat({
    attemptId,
    userId,
    active:
      holding &&
      (phase === "sound_check" ||
        phase === "practice" ||
        phase === "exam" ||
        phase === "review" ||
        phase === "interrupted"),
    token: state.token,
    audioPos: () => audioPosRef.current(),
    now: () => Date.now() + offsetRef.current,
    onReply: (reply: HeartbeatResult) => {
      applyReply(reply);
    },
    onLeaseLost: () => {
      dispatch({ type: "lost" });
    },
    onClosed: markClosed,
  });

  // Time is up: send the last answers, then wait for the server to close the attempt.
  const clockBase = state.clock;
  const running = phase === "exam" || phase === "review";
  const [timeUpNow, setTimeUpNow] = useState(false);
  useEffect(() => {
    if (!running || clockBase === null) {
      setTimeUpNow(false);
      return undefined;
    }
    const left = remainingOf(clockBase);
    setTimeUpNow(left === 0);
    if (left === 0) {
      return undefined;
    }
    const timer = setTimeout(() => {
      setTimeUpNow(true);
    }, left);
    return () => {
      clearTimeout(timer);
    };
  }, [running, clockBase]);
  useEffect(() => {
    if (!timeUpNow || !running) {
      return undefined;
    }
    commitAll();
    const poll = setInterval(() => {
      void api
        .getAttempt(attemptId)
        .then((fresh) => {
          applyReply(fresh);
        })
        .catch(() => undefined);
    }, POLL_MS);
    return () => {
      clearInterval(poll);
    };
  }, [timeUpNow, running, api, attemptId, applyReply, commitAll]);

  // The server believes a timeout submit in the last 3 seconds before its deadline and closes the
  // attempt itself 15 seconds after it, so the last answers go out at once and again until it answers.
  useEffect(() => {
    if (!timeUpNow || !running) {
      return undefined;
    }
    void submitRef.current("timeout");
    const again = setInterval(() => {
      void submitRef.current("timeout");
    }, TIMEOUT_RETRY_MS);
    return () => {
      clearInterval(again);
    };
  }, [timeUpNow, running]);

  // The leave guard of the browser while an exam runs.
  const guarded = (phase === "exam" || phase === "review") && !leaving;
  useEffect(() => {
    if (!guarded) {
      return undefined;
    }
    const onUnload = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener("beforeunload", onUnload);
    return () => {
      window.removeEventListener("beforeunload", onUnload);
    };
  }, [guarded]);
  const blocker = useBlocker(() => guarded && !leavingRef.current);
  useEffect(() => {
    if (blocker.state === "blocked") {
      setExitAsked(true);
    }
  }, [blocker.state]);

  const claim = useCallback(async () => {
    dispatch({ type: "claiming" });
    try {
      const device = describeDevice(navigator.userAgent).name;
      const result = await api.claimAttempt(attemptId, device, uuidv7());
      writeLease(userId, attemptId, result.lease_token);
      tokenRef.current = result.lease_token;
      await raiseSeq(userId, attemptId, result.version);
      await applyServer(userId, attemptId, result.responses, "claim");
      await reloadValues();
      await adoptAnnotations(result.annotations);
      applyReply({
        state: result.state,
        server_time: result.server_time,
        remaining_ms: result.remaining_ms,
      });
      try {
        applyReply(await api.getAttempt(attemptId));
      } catch {
        /* The audio position is only a convenience. */
      }
      revealRef.current?.adopt(result.practice?.revealed ?? []);
      dispatch({ type: "claimed", token: result.lease_token });
      outbox.resume().catch(() => undefined);
      resumeAnnotations();
    } catch (error) {
      if (error instanceof ApiError && error.status === 409 && error.code === "ALREADY_SUBMITTED") {
        markClosed();
        return;
      }
      dispatch({ type: "claim_failed", error });
    }
  }, [
    api,
    attemptId,
    userId,
    applyReply,
    reloadValues,
    outbox,
    adoptAnnotations,
    resumeAnnotations,
  ]);

  const leaveToLibrary = useCallback(() => {
    leavingRef.current = true;
    setLeaving(true);
    clearLease(userId, attemptId);
    void queryClient.invalidateQueries({ queryKey: ["attempt", attemptId] });
    void navigate("/library", { replace: true });
  }, [userId, attemptId, queryClient, navigate]);

  const sendAndLeave = useCallback(async () => {
    const outcome = await syncUnsent(api, userId, attemptId);
    if (outcome.status === "failed") {
      return false;
    }
    leaveToLibrary();
    return true;
  }, [api, userId, attemptId, leaveToLibrary]);

  const exit = useCallback(async () => {
    const token = tokenRef.current;
    leavingRef.current = true;
    if (token !== null && !stateRef.current.lost && !stateRef.current.closed) {
      await outbox.flush();
      try {
        await api.leaveAttempt(attemptId, token, uuidv7());
      } catch {
        /* Leaving is a courtesy to the server; the clock keeps running either way. */
      }
    }
    if (blocker.state === "blocked") {
      blocker.proceed();
      return;
    }
    leaveToLibrary();
  }, [api, attemptId, outbox, blocker, leaveToLibrary]);

  const askExit = useCallback(
    (open: boolean) => {
      setExitAsked(open);
      if (!open && blocker.state === "blocked") {
        blocker.reset();
      }
    },
    [blocker],
  );

  // An exam event is sent until the server answers; a repeat is harmless. The retry ends when
  // the room closes, the lease changes hands or the attempt is closed.
  const sendEvent = useCallback(
    async (type: AttemptEventType): Promise<EventOutcome> => {
      const token = tokenRef.current;
      if (token === null) {
        return { accepted: false, code: "NO_LEASE" };
      }
      const holds = () =>
        alive.current &&
        tokenRef.current === token &&
        !stateRef.current.lost &&
        !stateRef.current.closed;
      const seq = await takeEventSeq(userId, attemptId);
      for (;;) {
        if (!holds()) {
          return { accepted: false, code: "STOPPED" };
        }
        try {
          const reply = await api.postAttemptEvent(attemptId, {
            lease_token: token,
            type,
            client_ts: new Date(Date.now() + offsetRef.current).toISOString(),
            seq,
          });
          if (!holds()) {
            return { accepted: false, code: "STOPPED" };
          }
          applyReply(reply);
          return { accepted: true, state: reply.state };
        } catch (error) {
          if (error instanceof ApiError && error.status === 409) {
            if (error.code === "ATTEMPT_LEASE_LOST") {
              dispatch({ type: "lost" });
            }
            if (error.code === "ALREADY_SUBMITTED") {
              markClosed();
            }
            return { accepted: false, code: error.code };
          }
          if (error instanceof ApiError && error.status < 500 && error.status !== 429) {
            return { accepted: false, code: error.code };
          }
          await new Promise((resolve) => setTimeout(resolve, EVENT_RETRY_MS));
        }
      }
    },
    [api, attemptId, userId, applyReply, markClosed],
  );

  const setAudioPos = useCallback((read: () => number | undefined) => {
    audioPosRef.current = read;
  }, []);

  const submitKeys = useRef<Record<"user" | "timeout", string | null>>({
    user: null,
    timeout: null,
  });
  const submitting = useRef(false);
  const [submitState, setSubmitState] = useState<SubmitState>("idle");
  const [submitProblem, setSubmitProblem] = useState<SubmitProblem>(null);

  // One call sends the last answers with the submit; a retry of the same press keeps its key.
  const submit = useCallback(
    async (reason: "user" | "timeout") => {
      const token = tokenRef.current;
      if (
        token === null ||
        submitting.current ||
        stateRef.current.lost ||
        stateRef.current.closed
      ) {
        return;
      }
      submitting.current = true;
      if (reason === "user") {
        setSubmitState("sending");
        setSubmitProblem(null);
      }
      try {
        for (const timer of timers.current.values()) {
          clearTimeout(timer);
        }
        timers.current.clear();
        await writes.current;
        await annotations.flush(reason === "user" ? 3000 : 500);
        await makeOps(userId, attemptId);
        let ops = await pending(userId, attemptId);
        if (ops.length > FINAL_OPS_MAX) {
          await outbox.flush();
          ops = await pending(userId, attemptId);
        }
        const sent = ops.slice(0, FINAL_OPS_MAX);
        const key = submitKeys.current[reason] ?? uuidv7();
        submitKeys.current[reason] = key;
        const result = await api.submitAttempt(
          attemptId,
          { lease_token: token, reason, final_ops: sent },
          key,
        );
        submitKeys.current[reason] = null;
        await markSent(
          userId,
          attemptId,
          sent.map((op) => op.op_id),
        );
        outbox.stop();
        setSubmitState("idle");
        applyReply({ state: result.state });
      } catch (error) {
        if (error instanceof ApiError && error.status === 409) {
          if (error.code === "ATTEMPT_LEASE_LOST") {
            dispatch({ type: "lost" });
            setSubmitState("idle");
            return;
          }
          if (error.code === "SECTION_LOCKED" || error.code === "ALREADY_SUBMITTED") {
            submitKeys.current[reason] = null;
            setSubmitState("idle");
            markClosed();
            return;
          }
        }
        if (reason === "user") {
          const again = !(error instanceof ApiError) || error.status >= 500 || error.status === 429;
          setSubmitProblem(again ? "retry" : "system");
          setSubmitState("failed");
        }
      } finally {
        submitting.current = false;
      }
    },
    [api, attemptId, userId, outbox, annotations, applyReply, markClosed],
  );
  const submitRef = useRef(submit);
  submitRef.current = submit;

  const resultPath =
    state.closed && isClosedState(state.serverState) ? `/attempts/${attemptId}/result` : null;

  const notFound = status.error instanceof ApiError && status.error.status === 404;
  return {
    attemptId,
    userId,
    phase: status.isError ? "error" : phase,
    serverState: state.serverState,
    notFound,
    loadError: status.error,
    retryLoad: () => {
      void status.refetch();
      void contentQuery.refetch();
    },
    content: contentQuery.data ?? null,
    contentError: contentQuery.error,
    values,
    readOnly: phase === "lost" || phase === "closed" || phase === "needs_claim",
    online,
    pendingCount: outStatus.pending,
    sendFailing: outStatus.failing,
    degraded,
    droppedNotice: dropped,
    fixableCode: fixable,
    holder: state.holder,
    clock: state.clock,
    audioPosMs: state.audioPosMs,
    claiming: state.claiming,
    claimError: state.claimError,
    flags: state.flags,
    interruptions: state.interruptions,
    announcement,
    timeUp: timeUpNow,
    answer,
    commit,
    commitAll,
    claim,
    sendAndLeave,
    exit,
    exitAsked,
    askExit,
    sendEvent,
    setAudioPos,
    announce,
    applyReply,
    hasToken: state.token !== null,
    leaving,
    annotations,
    submit,
    submitState,
    submitProblem,
    resultPath,
    mode: status.data?.mode ?? "exam",
    practice: status.data?.practice ?? null,
    reveal,
  };
}
