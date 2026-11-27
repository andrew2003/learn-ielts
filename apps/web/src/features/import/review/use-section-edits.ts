import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { Skill, SectionOp, SectionPreview } from "../../../api/content";
import { useApi } from "../../../api/context";
import { ApiError, NetworkError } from "../../../api/errors";
import { uuidv7 } from "../../../api/uuid";
import { applyPending } from "./apply-pending";
import {
  MAX_BATCH,
  addOp,
  loadQueue,
  queueStorageKey,
  sameIds,
  saveQueue,
  targetOf,
} from "./edit-queue";
import type { NewOp, QueueState } from "./edit-queue";
import { sectionKey } from "./section-key";

/** How many times one flush may read the section again or drop refused ops before it stops. */
const MAX_ROUNDS = 6;

export type SaveState = "idle" | "saving" | "saved";
export type UndoNote = "nothing" | "failed" | null;

export interface SectionEdits {
  view: SectionPreview;
  unsent: number;
  save: SaveState;
  online: boolean;
  /** Error codes by question number and by part, set when the server refused an op. */
  questionErrors: ReadonlyMap<number, string>;
  partErrors: ReadonlyMap<number, string>;
  clearError: (target: { question: number } | { part: number }) => void;
  enqueue: (op: NewOp) => void;
  retry: () => void;
  undo: () => void;
  undoBusy: boolean;
  undoNote: UndoNote;
}

interface Options {
  importId: string;
  skill: Skill;
  userId: string;
  section: SectionPreview;
  online: boolean;
}

const fieldIndex = /^ops\[(\d+)\]/;

/**
 * A refusal that a later try of the same request would meet again. A 401
 * is not one: the edit is sent once the owner has signed in again.
 */
function refusedForGood(status: number): boolean {
  return status >= 400 && status < 500 && ![401, 408, 429].includes(status);
}

function describe(error: unknown): { code: string } {
  return { code: error instanceof ApiError ? error.code : "UNKNOWN" };
}

export function useSectionEdits({
  importId,
  skill,
  userId,
  section,
  online,
}: Options): SectionEdits {
  const api = useApi();
  const queryClient = useQueryClient();
  const storageKey = queueStorageKey(userId, importId, skill);
  const cacheKey = useMemo(() => sectionKey(importId, skill), [importId, skill]);
  const initial = useRef<QueueState | null>(null);
  initial.current ??= loadQueue(localStorage, storageKey);
  const [queue, setQueue] = useState<QueueState>(initial.current);
  const queueRef = useRef(queue);
  const inFlight = useRef(new Set<string>());
  const running = useRef(false);
  const [save, setSave] = useState<SaveState>("idle");
  const [questionErrors, setQuestionErrors] = useState<ReadonlyMap<number, string>>(new Map());
  const [partErrors, setPartErrors] = useState<ReadonlyMap<number, string>>(new Map());
  const [undoBusy, setUndoBusy] = useState(false);
  const [undoNote, setUndoNote] = useState<UndoNote>(null);
  const undoKey = useRef<string | null>(null);

  const update = useCallback(
    (change: (state: QueueState) => QueueState) => {
      const next = change(queueRef.current);
      queueRef.current = next;
      saveQueue(localStorage, storageKey, next);
      setQueue(next);
    },
    [storageKey],
  );

  const refuse = useCallback((op: SectionOp, code: string) => {
    const target = targetOf(op);
    if ("question" in target) {
      setQuestionErrors((current) => new Map(current).set(target.question, code));
    } else {
      setPartErrors((current) => new Map(current).set(target.part, code));
    }
  }, []);

  const flush = useCallback(async () => {
    if (running.current || !navigator.onLine) {
      return;
    }
    running.current = true;
    try {
      for (let round = 0; round < MAX_ROUNDS; round += 1) {
        const ops = queueRef.current.ops.slice(0, MAX_BATCH);
        if (ops.length === 0) {
          break;
        }
        const ids = ops.map((op) => op.op_id);
        const known = queueRef.current.batch;
        const key = known !== null && sameIds(known.ids, ids) ? known.key : uuidv7();
        update((state) => ({ ...state, batch: { key, ids } }));
        const revision = queryClient.getQueryData<SectionPreview>(cacheKey)?.revision;
        if (revision === undefined) {
          break;
        }
        inFlight.current = new Set(ids);
        setSave("saving");
        try {
          const next = await api.editImportSection(importId, skill, revision, ops, key);
          queryClient.setQueryData(cacheKey, next);
          update((state) => ({
            ops: state.ops.filter((op) => !ids.includes(op.op_id)),
            batch: null,
          }));
          setSave("saved");
        } catch (error) {
          inFlight.current = new Set();
          if (error instanceof NetworkError) {
            setSave("idle");
            return;
          }
          if (error instanceof ApiError && error.status === 412) {
            update((state) => ({ ...state, batch: null }));
            try {
              queryClient.setQueryData(cacheKey, await api.getImportSection(importId, skill));
            } catch {
              setSave("idle");
              return;
            }
            continue;
          }
          if (error instanceof ApiError && error.status === 422) {
            const refused = new Map<number, string>();
            for (const entry of error.errors) {
              const hit = fieldIndex.exec(entry.field);
              if (hit?.[1] !== undefined && !refused.has(Number(hit[1]))) {
                refused.set(Number(hit[1]), entry.code);
              }
            }
            if (refused.size > 0) {
              for (const [index, code] of refused) {
                const op = ops[index];
                if (op !== undefined) {
                  refuse(op, code);
                }
              }
              const dropped = new Set(
                [...refused.keys()].flatMap((index) => ops[index]?.op_id ?? []),
              );
              update((state) => ({
                ops: state.ops.filter((op) => !dropped.has(op.op_id)),
                batch: null,
              }));
              continue;
            }
          }
          if (error instanceof ApiError && refusedForGood(error.status)) {
            const first = ops[0];
            if (first !== undefined) {
              refuse(first, describe(error).code);
            }
            update((state) => ({
              ops: state.ops.filter((op) => !ids.includes(op.op_id)),
              batch: null,
            }));
            continue;
          }
          setSave("idle");
          return;
        } finally {
          inFlight.current = new Set();
        }
      }
    } finally {
      running.current = false;
      setSave((current) => (current === "saving" ? "idle" : current));
    }
  }, [api, cacheKey, importId, queryClient, refuse, skill, update]);

  useEffect(() => {
    if (online && queue.ops.length > 0) {
      void flush();
    }
    // A change of the queue is sent by `enqueue`; this runs on mount and when the network is back.
  }, [online, flush]);

  const enqueue = useCallback(
    (op: NewOp) => {
      const full: SectionOp = { ...op, op_id: uuidv7() };
      const target = targetOf(full);
      if ("question" in target) {
        setQuestionErrors((current) => {
          const next = new Map(current);
          next.delete(target.question);
          return next;
        });
      } else {
        setPartErrors((current) => {
          const next = new Map(current);
          next.delete(target.part);
          return next;
        });
      }
      setUndoNote(null);
      update((state) => ({ ...state, ops: addOp(state.ops, full, inFlight.current) }));
      void flush();
    },
    [flush, update],
  );

  const clearError = useCallback((target: { question: number } | { part: number }) => {
    if ("question" in target) {
      setQuestionErrors((current) => {
        const next = new Map(current);
        next.delete(target.question);
        return next;
      });
    } else {
      setPartErrors((current) => {
        const next = new Map(current);
        next.delete(target.part);
        return next;
      });
    }
  }, []);

  const undo = useCallback(() => {
    if (undoBusy || queueRef.current.ops.length > 0 || running.current) {
      return;
    }
    setUndoBusy(true);
    setUndoNote(null);
    undoKey.current ??= uuidv7();
    api
      .undoImportSection(importId, skill, undoKey.current)
      .then((next) => {
        queryClient.setQueryData(cacheKey, next);
        undoKey.current = null;
      })
      .catch((error: unknown) => {
        if (error instanceof ApiError && error.code === "NOTHING_TO_UNDO") {
          undoKey.current = null;
          setUndoNote("nothing");
          return;
        }
        if (error instanceof ApiError) {
          undoKey.current = null;
        }
        setUndoNote("failed");
      })
      .finally(() => {
        setUndoBusy(false);
      });
  }, [api, cacheKey, importId, queryClient, skill, undoBusy]);

  const view = useMemo(() => applyPending(section, queue.ops), [section, queue.ops]);

  return {
    view,
    unsent: queue.ops.length,
    save,
    online,
    questionErrors,
    partErrors,
    clearError,
    enqueue,
    retry: () => {
      void flush();
    },
    undo,
    undoBusy,
    undoNote,
  };
}
