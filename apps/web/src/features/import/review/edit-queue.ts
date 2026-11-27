import type { SectionOp } from "../../../api/content";

export type NewOp = SectionOp extends infer Each
  ? Each extends { op_id: string }
    ? Omit<Each, "op_id">
    : never
  : never;

export interface QueueState {
  ops: SectionOp[];
  /** The request key of the last batch sent, kept so a repeat of the same batch keeps its key. */
  batch: { key: string; ids: string[] } | null;
}

export const EMPTY_QUEUE: QueueState = { ops: [], batch: null };
export const MAX_BATCH = 100;

export function queueStorageKey(userId: string, importId: string, skill: string): string {
  return `learn-ielts:import-edits:v1:${userId}:${importId}:${skill}`;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isOp(value: unknown): value is SectionOp {
  return isRecord(value) && typeof value["op"] === "string" && typeof value["op_id"] === "string";
}

export function loadQueue(storage: Storage, key: string): QueueState {
  try {
    const parsed: unknown = JSON.parse(storage.getItem(key) ?? "null");
    if (!isRecord(parsed) || !Array.isArray(parsed["ops"])) {
      return EMPTY_QUEUE;
    }
    const ops = (parsed["ops"] as unknown[]).filter(isOp);
    const batch = parsed["batch"];
    const valid =
      isRecord(batch) && typeof batch["key"] === "string" && Array.isArray(batch["ids"])
        ? { key: batch["key"], ids: (batch["ids"] as unknown[]).map(String) }
        : null;
    return { ops, batch: valid };
  } catch {
    return EMPTY_QUEUE;
  }
}

export function saveQueue(storage: Storage, key: string, state: QueueState): void {
  try {
    if (state.ops.length === 0) {
      storage.removeItem(key);
    } else {
      storage.setItem(key, JSON.stringify(state));
    }
  } catch {
    // Without storage the queue lives in memory only.
  }
}

function replaces(next: SectionOp, old: SectionOp): boolean {
  if (next.op === "set_answer" && old.op === "set_answer") {
    return next.question === old.question;
  }
  if (next.op === "set_audio_cut" && old.op === "set_audio_cut") {
    return next.part === old.part;
  }
  return false;
}

/** Adds an op; an unsent earlier op that it replaces is dropped. Ops already on their way stay. */
export function addOp(
  ops: SectionOp[],
  next: SectionOp,
  inFlight: ReadonlySet<string>,
): SectionOp[] {
  return [...ops.filter((old) => inFlight.has(old.op_id) || !replaces(next, old)), next];
}

export function sameIds(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}

/** The question or part an op belongs to, for showing its error. */
export function targetOf(op: SectionOp): { question: number } | { part: number } {
  return "question" in op ? { question: op.question } : { part: op.part };
}
