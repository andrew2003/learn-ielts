import type { BlankReason, DiagnosisFacts } from "../../api/learning";

export const MAX_REPLAYS = 50;

export interface FactsState {
  answer: string;
  replays: number;
  speed: number;
  known: Record<string, boolean | null>;
  blankReason: BlankReason | null;
  guessed: boolean;
  transcriptShownAfter: number | null;
}

export type FactsEvent =
  | { type: "know"; word: string; known: boolean | null }
  | { type: "replayed" }
  | { type: "speed"; speed: number }
  | { type: "shown" }
  | { type: "answered"; text: string }
  | { type: "guessed"; guessed: boolean }
  | { type: "blank"; reason: BlankReason | null };

export function initialFacts(): FactsState {
  return {
    answer: "",
    replays: 0,
    speed: 1,
    known: {},
    blankReason: null,
    guessed: false,
    transcriptShownAfter: null,
  };
}

export function reduceFacts(state: FactsState, event: FactsEvent): FactsState {
  switch (event.type) {
    case "know":
      return { ...state, known: { ...state.known, [event.word]: event.known } };
    case "replayed":
      return { ...state, replays: Math.min(MAX_REPLAYS, state.replays + 1) };
    case "speed":
      return { ...state, speed: event.speed };
    case "shown":
      return state.transcriptShownAfter === null
        ? { ...state, transcriptShownAfter: state.replays }
        : state;
    case "answered":
      return { ...state, answer: event.text };
    case "guessed":
      return { ...state, guessed: event.guessed };
    case "blank":
      return { ...state, blankReason: event.reason };
  }
}

export function toFacts(state: FactsState, keywords: readonly string[]): DiagnosisFacts {
  const answer = state.answer.trim();
  return {
    user_answer: answer === "" ? null : answer,
    replays: state.replays,
    speed: state.speed,
    keyword_checks: keywords.map((word) => ({ word, known: state.known[word] ?? null })),
    blank_reason: state.blankReason,
    guessed: state.guessed,
  };
}
