import type { TranscriptSentence } from "../../../api/learning";

export type LoopProblem = "DIFFERENT_PARTS" | "B_BEFORE_A";

export interface ToolState {
  currentId: string | null;
  repeat: boolean;
  aId: string | null;
  bId: string | null;
  problem: LoopProblem | null;
}

export type ToolAction =
  | { type: "select"; id: string }
  | { type: "toggleRepeat" }
  | { type: "setA"; sentences: readonly TranscriptSentence[] }
  | { type: "setB"; sentences: readonly TranscriptSentence[] }
  | { type: "clearLoop" };

export const initialToolState: ToolState = {
  currentId: null,
  repeat: false,
  aId: null,
  bId: null,
  problem: null,
};

export function orderSentences(sentences: readonly TranscriptSentence[]): TranscriptSentence[] {
  return [...sentences].sort((a, b) => a.part - b.part || a.index - b.index);
}

export function neighbour(
  sentences: readonly TranscriptSentence[],
  currentId: string | null,
  delta: 1 | -1,
): TranscriptSentence | undefined {
  const at = sentences.findIndex((sentence) => sentence.id === currentId);
  if (at < 0) {
    return delta === 1 ? sentences[0] : undefined;
  }
  return sentences[at + delta];
}

export interface LoopRange {
  part: number;
  startMs: number;
  endMs: number;
}

/** The loop between two sentences of one part, or the reason it cannot be made. */
export function loopRange(
  sentences: readonly TranscriptSentence[],
  aId: string | null,
  bId: string | null,
): { range: LoopRange } | { problem: LoopProblem } | null {
  const a = sentences.find((sentence) => sentence.id === aId);
  const b = sentences.find((sentence) => sentence.id === bId);
  if (a === undefined || b === undefined) {
    return null;
  }
  if (a.part !== b.part) {
    return { problem: "DIFFERENT_PARTS" };
  }
  if (b.start_ms < a.start_ms) {
    return { problem: "B_BEFORE_A" };
  }
  return { range: { part: a.part, startMs: a.start_ms, endMs: b.end_ms } };
}

export function toolReducer(state: ToolState, action: ToolAction): ToolState {
  switch (action.type) {
    case "select": {
      const looping = state.aId !== null && state.bId !== null;
      return {
        ...state,
        currentId: action.id,
        problem: null,
        ...(looping ? { aId: null, bId: null } : {}),
      };
    }
    case "toggleRepeat":
      return { ...state, repeat: !state.repeat };
    case "setA":
    case "setB": {
      if (state.currentId === null) {
        return state;
      }
      const next =
        action.type === "setA"
          ? { ...state, aId: state.currentId }
          : { ...state, bId: state.currentId };
      const made = loopRange(action.sentences, next.aId, next.bId);
      if (made !== null && "problem" in made) {
        return { ...state, problem: made.problem };
      }
      return { ...next, problem: null };
    }
    case "clearLoop":
      return { ...state, aId: null, bId: null, problem: null };
  }
}
