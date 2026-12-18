import type { DictationLevel, DictationSaved } from "../../../api/learning";

type LevelStorage = Pick<Storage, "getItem" | "setItem">;

export interface LevelState {
  /** What the last save answered; `words` before the first one. */
  next: DictationLevel;
  /** The learner's own pick, kept until the server moves the level. */
  choice: DictationLevel | null;
}

export interface LevelNote {
  change: "raise" | "lower";
  level: DictationLevel;
  /** The level in use before the change, for Undo. */
  previous: DictationLevel;
}

export const LEVELS: readonly DictationLevel[] = ["words", "half", "full"];

const isLevel = (value: unknown): value is DictationLevel =>
  value === "words" || value === "half" || value === "full";

export const levelKey = (userId: string): string => `learn-ielts:dictation-level:v1:${userId}`;

export function readLevel(storage: LevelStorage | null, userId: string): LevelState {
  try {
    const text = storage?.getItem(levelKey(userId));
    if (text !== null && text !== undefined) {
      const parsed = JSON.parse(text) as { next?: unknown; choice?: unknown };
      return {
        next: isLevel(parsed.next) ? parsed.next : "words",
        choice: isLevel(parsed.choice) ? parsed.choice : null,
      };
    }
  } catch {
    // An unreadable record starts again from the first level.
  }
  return { next: "words", choice: null };
}

function write(storage: LevelStorage | null, userId: string, state: LevelState): void {
  try {
    storage?.setItem(levelKey(userId), JSON.stringify(state));
  } catch {
    // The choice then lasts for this page load only.
  }
}

export const effectiveLevel = (state: LevelState): DictationLevel => state.choice ?? state.next;

export function chooseLevel(
  storage: LevelStorage | null,
  userId: string,
  level: DictationLevel,
): LevelState {
  const state = { ...readLevel(storage, userId), choice: level };
  write(storage, userId, state);
  return state;
}

/** Takes the answer of a save: the next level becomes the default; a raise or lower drops the manual pick. */
export function applySaved(
  storage: LevelStorage | null,
  userId: string,
  saved: DictationSaved,
): { state: LevelState; note: LevelNote | null } {
  const before = readLevel(storage, userId);
  const moved = saved.change !== "keep";
  const state: LevelState = { next: saved.next_level, choice: moved ? null : before.choice };
  write(storage, userId, state);
  return {
    state,
    note: moved
      ? {
          change: saved.change as "raise" | "lower",
          level: saved.next_level,
          previous: effectiveLevel(before),
        }
      : null,
  };
}

/** Sets or clears the manual pick: `null` means the level follows the server. */
export function setChoice(
  storage: LevelStorage | null,
  userId: string,
  level: DictationLevel | null,
): LevelState {
  const state = { ...readLevel(storage, userId), choice: level };
  write(storage, userId, state);
  return state;
}
