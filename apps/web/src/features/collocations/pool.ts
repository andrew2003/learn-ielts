import type { ApiClient } from "../../api/client";
import { ApiError } from "../../api/errors";
import { exerciseFor } from "./exercises";
import type { Exercise, PracticeKind } from "./exercises";

export const ROUND = 8;
const BATCH = 8;
const MAX_READS = 32;
const LIST_LIMIT = 100;

function shuffled<T>(items: T[]): T[] {
  const out = [...items];
  for (let at = out.length - 1; at > 0; at -= 1) {
    const other = Math.floor(Math.random() * (at + 1));
    const held = out[at] as T;
    out[at] = out[other] as T;
    out[other] = held;
  }
  return out;
}

/** A phrase deleted since the list was read is left out. */
const gone = (error: unknown): null => {
  if (error instanceof ApiError && error.status === 404) {
    return null;
  }
  throw error;
};

/** Up to eight questions about learned phrases, reading no more details than needed. */
export async function buildRound(api: ApiClient, kind: PracticeKind): Promise<Exercise[]> {
  const page = await api.listCollocations({ limit: LIST_LIMIT, state: "active" }, null);
  const learned = shuffled(page.items.filter((item) => item.step === "done")).slice(0, MAX_READS);
  const round: Exercise[] = [];
  for (let from = 0; from < learned.length && round.length < ROUND; from += BATCH) {
    const details = await Promise.all(
      learned.slice(from, from + BATCH).map((item) => api.getCollocation(item.id).catch(gone)),
    );
    for (const detail of details) {
      const exercise = detail === null ? null : exerciseFor(kind, detail);
      if (exercise !== null && round.length < ROUND) {
        round.push(exercise);
      }
    }
  }
  return round;
}
