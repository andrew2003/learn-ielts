import type { ReviewItem, ReviewRating } from "../../api/vocabulary";
import { MAX_PAIRS, buildBoard } from "../games/pairs";
import type { Board } from "../games/pairs";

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
  /** Turns shown as flashcards although they name a game. */
  plain: ReadonlySet<number>;
  /** The pairs game under way; its turns, by id, start at `index`. */
  board: Board<number> | null;
}

const isPair = (state: SessionState, turn: Turn): boolean =>
  turn.item.game === "synonym_pairs" && turn.repeat === 0 && !state.plain.has(turn.id);

/**
 * When a pairs turn comes up, gathers it and the next ones into one board and moves them next to
 * each other. Cards that do not fit are flashcards.
 */
function gathered(state: SessionState, random: () => number): SessionState {
  const current = state.turns[state.index];
  if (current === undefined || !isPair(state, current)) {
    return state;
  }
  const later = state.turns.slice(state.index + 1);
  const group = [current, ...later.filter((turn) => isPair(state, turn)).slice(0, MAX_PAIRS - 1)];
  const board = buildBoard(
    group.map((turn) => ({
      key: turn.id,
      headword: turn.item.face.headword,
      synonyms: turn.item.synonyms,
    })),
    random,
  );
  const fits = new Set(board?.pairs.map((pair) => pair.key));
  const left = group.filter((turn) => !fits.has(turn.id));
  return {
    ...state,
    turns: [
      ...state.turns.slice(0, state.index),
      ...group.filter((turn) => fits.has(turn.id)),
      ...left,
      ...later.filter((turn) => !group.includes(turn)),
    ],
    plain: new Set([...state.plain, ...left.map((turn) => turn.id)]),
    board,
  };
}

export const startSession = (items: ReviewItem[], random: () => number): SessionState =>
  gathered(
    {
      turns: items.map((item, id) => ({ id, item, repeat: 0 })),
      index: 0,
      side: "front",
      done: [],
      undo: null,
      plain: new Set(),
      board: null,
    },
    random,
  );

export const showPlain = (state: SessionState, turnId: number): SessionState => ({
  ...state,
  plain: new Set([...state.plain, turnId]),
});

const retryOf = (turns: Turn[], turn: Turn): Turn => ({
  id: Math.max(...turns.map((other) => other.id)) + 1,
  item: turn.item,
  repeat: turn.repeat + 1,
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
  const retry: Turn | null = again ? retryOf(state.turns, turn) : null;
  const record: Rated = { opId, turn, rating, retryId: retry?.id ?? null };
  return {
    ...state,
    turns: retry === null ? state.turns : [...state.turns, retry],
    done: [...state.done, record],
    undo: undoable ? record : null,
  };
}

/** Replaces the rating of a game answer; the retry turn follows the new rating. */
export function rerated(
  state: SessionState,
  turn: Turn,
  opId: string,
  rating: ReviewRating,
): SessionState {
  const old = state.done.find((record) => record.turn.id === turn.id);
  if (old === undefined) {
    return state;
  }
  const kept = state.turns.filter((other) => other.id !== old.retryId);
  const retry = rating === "again" && turn.repeat < MAX_REPEATS ? retryOf(state.turns, turn) : null;
  const record: Rated = { opId, turn, rating, retryId: retry?.id ?? null };
  return {
    ...state,
    turns: retry === null ? kept : [...kept, retry],
    done: state.done.map((other) => (other === old ? record : other)),
  };
}

export const moveOn = (state: SessionState, random: () => number): SessionState =>
  gathered(
    {
      ...state,
      index: state.index + (state.board?.pairs.length ?? 1),
      side: "front",
      board: null,
    },
    random,
  );

export function takeBack(state: SessionState): SessionState {
  const last = state.undo;
  if (last === null) {
    return state;
  }
  const turns = state.turns.filter((turn) => turn.id !== last.retryId);
  return {
    ...state,
    board: null,
    turns,
    index: turns.findIndex((turn) => turn.id === last.turn.id),
    side: "back",
    done: state.done.filter((record) => record !== last),
    undo: null,
  };
}
