import type { AttemptState } from "../../api/practice";
import { baseFrom } from "./clock";
import type { ClockBase } from "./clock";

export type RoomPhase =
  | "loading"
  | "needs_claim"
  | "sound_check"
  | "exam"
  | "practice"
  | "review"
  | "interrupted"
  | "lost"
  | "closed"
  | "error";

export interface RoomState {
  loaded: boolean;
  serverState: AttemptState | null;
  token: string | null;
  lost: boolean;
  closed: boolean;
  clock: ClockBase | null;
  audioPosMs: number | null;
  holder: { deviceName: string; lastSeenAt: string } | null;
  claiming: boolean;
  claimError: unknown;
  flags: string[];
  interruptions: { count: number; total_ms: number } | null;
}

export const initialState: RoomState = {
  loaded: false,
  serverState: null,
  token: null,
  lost: false,
  closed: false,
  clock: null,
  audioPosMs: null,
  holder: null,
  claiming: false,
  claimError: null,
  flags: [],
  interruptions: null,
};

export type RoomAction =
  | {
      type: "reply";
      state?: AttemptState;
      remainingMs?: number | undefined;
      audioPosMs?: number | undefined;
      holder?: { deviceName: string; lastSeenAt: string };
      flags?: string[];
      interruptions?: { count: number; total_ms: number };
      clockKnown: boolean;
    }
  | { type: "token"; token: string | null }
  | { type: "lost" }
  | { type: "closed" }
  | { type: "claiming" }
  | { type: "claim_failed"; error: unknown }
  | { type: "claimed"; token: string };

const CLOSED_STATES: readonly AttemptState[] = ["submitted", "graded", "expired"];
export const isClosedState = (state: AttemptState | null): boolean =>
  state !== null && CLOSED_STATES.includes(state);

export function roomReducer(state: RoomState, action: RoomAction): RoomState {
  switch (action.type) {
    case "reply": {
      const next: RoomState = { ...state, loaded: true };
      if (action.state !== undefined) {
        next.serverState = action.state;
      }
      if (action.clockKnown) {
        next.clock = action.remainingMs === undefined ? null : baseFrom(action.remainingMs);
      }
      if (action.audioPosMs !== undefined) {
        next.audioPosMs = action.audioPosMs;
      }
      if (action.holder !== undefined) {
        next.holder = action.holder;
      }
      if (action.flags !== undefined) {
        next.flags = action.flags;
      }
      if (action.interruptions !== undefined) {
        next.interruptions = action.interruptions;
      }
      if (isClosedState(next.serverState)) {
        next.closed = true;
      }
      return next;
    }
    case "token":
      return { ...state, token: action.token };
    case "lost":
      return { ...state, lost: true };
    case "closed":
      return { ...state, closed: true };
    case "claiming":
      return { ...state, claiming: true, claimError: null };
    case "claim_failed":
      return { ...state, claiming: false, claimError: action.error };
    case "claimed":
      return { ...state, claiming: false, claimError: null, lost: false, token: action.token };
  }
}

export function derivePhase(state: RoomState): RoomPhase {
  if (!state.loaded || state.serverState === null) {
    return "loading";
  }
  if (state.closed) {
    return "closed";
  }
  if (state.lost) {
    return "lost";
  }
  if (state.token === null) {
    return "needs_claim";
  }
  switch (state.serverState) {
    case "created":
    case "sound_check":
      return "sound_check";
    case "listening":
      return "exam";
    case "practicing":
      return "practice";
    case "review_2min":
      return "review";
    case "interrupted":
      return "interrupted";
    default:
      return "error";
  }
}
