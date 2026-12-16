import type { ReviewItem, ReviewRating } from "../../api/vocabulary";

/** A forgotten card comes back this many more times at most. */
export const MAX_REPEATS = 2;

export interface Turn {
  id: number;
  item: ReviewItem;
  repeat: number;
}

export interface Rated {
  opId: string;
  turn: Turn;
  rating: ReviewRating;
  /** The turn that was added for the retry, if any. */
  retryId: number | null;
}

export interface SessionState {
  turns: Turn[];
  index: number;
  side: "front" | "back";
  done: Rated[];
  /** Only a flashcard rating can be taken back, and only the last one. */
  undo: Rated | null;
}

export const startSession = (items: ReviewItem[]): SessionState => ({
  turns: items.map((item, id) => ({ id, item, repeat: 0 })),
  index: 0,
  side: "front",
  done: [],
  undo: null,
});

/** Records a rating; the position does not move. */
export function rated(
  state: SessionState,
  turn: Turn,
  opId: string,
  rating: ReviewRating,
  undoable: boolean,
): SessionState {
  const again = rating === "again" && turn.repeat < MAX_REPEATS;
  const retry: Turn | null = again
    ? { id: state.turns.length + state.done.length, item: turn.item, repeat: turn.repeat + 1 }
    : null;
  const record: Rated = { opId, turn, rating, retryId: retry?.id ?? null };
  return {
    ...state,
    turns: retry === null ? state.turns : [...state.turns, retry],
    done: [...state.done, record],
    undo: undoable ? record : null,
  };
}

export const moveOn = (state: SessionState): SessionState => ({
  ...state,
  index: state.index + 1,
  side: "front",
});

export function takeBack(state: SessionState): SessionState {
  const last = state.undo;
  if (last === null) {
    return state;
  }
  const turns = state.turns.filter((turn) => turn.id !== last.retryId);
  return {
    turns,
    index: turns.findIndex((turn) => turn.id === last.turn.id),
    side: "back",
    done: state.done.filter((record) => record !== last),
    undo: null,
  };
}
