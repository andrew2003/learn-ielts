import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { ApiClient } from "../../../api/client";
import type { Annotations } from "../../../api/practice";
import { addHighlight, clearHighlights, setMarks, setNote } from "./model";
import type { Item, Span } from "./model";
import { adoptServer, readAnnotations, writeItems } from "./store";
import { AnnotationSync } from "./sync";

export interface AnnotationsHost {
  api: Pick<ApiClient, "putAttemptAnnotations" | "getAttemptAnnotations">;
  userId: string;
  attemptId: string;
  token: () => string | null;
  /** The room may change annotations: it holds the lease. */
  writable: boolean;
  onLeaseLost: () => void;
  onClosed: () => void;
  onFixable: (code: string) => void;
}

export interface AnnotationsHandle {
  items: Item[];
  /** The last change was refused because the list is full. */
  full: boolean;
  highlight: (questionId: string, spans: readonly Span[]) => void;
  clearHighlights: (questionId: string) => void;
  setMark: (questionIds: readonly string[], on: boolean) => void;
  setNote: (questionId: string, text: string) => void;
  /** The server sent its list (first read or after a claim). */
  adopt: (server: Annotations) => Promise<void>;
  /** Sends what is waiting; gives up waiting after `limitMs`. */
  flush: (limitMs: number) => Promise<void>;
  /** Sends the waiting list now, for a page that is closing. */
  flushNow: () => void;
  resume: () => void;
}

const SAME: Item[] = [];

export function useAnnotations(host: AnnotationsHost): AnnotationsHandle {
  const { api, userId, attemptId, writable } = host;
  const [items, setItems] = useState<Item[]>(SAME);
  const [full, setFull] = useState(false);
  const itemsRef = useRef<Item[]>(SAME);
  const writes = useRef<Promise<unknown>>(Promise.resolve());
  /** Counts the learner's changes, so a late server list never covers a newer edit. */
  const changes = useRef(0);
  const latest = useRef(host);
  latest.current = host;
  const alive = useRef(true);

  const sync = useMemo(
    () =>
      new AnnotationSync({
        api,
        userId,
        attemptId,
        token: () => latest.current.token(),
        onLeaseLost: () => {
          latest.current.onLeaseLost();
        },
        onClosed: () => {
          latest.current.onClosed();
        },
        onFixable: (code) => {
          latest.current.onFixable(code);
        },
      }),
    [api, userId, attemptId],
  );

  const show = useCallback((next: Item[]) => {
    itemsRef.current = next;
    if (alive.current) {
      setItems(next);
    }
  }, []);

  useEffect(() => {
    alive.current = true;
    sync.attach();
    let current = true;
    void readAnnotations(userId, attemptId).then((stored) => {
      if (current && stored !== null && itemsRef.current === SAME) {
        show(stored.items);
      }
    });
    return () => {
      current = false;
      alive.current = false;
      sync.detach();
    };
  }, [sync, userId, attemptId, show]);

  useEffect(() => {
    if (writable) {
      void sync.retryNow();
    }
  }, [writable, sync]);

  const apply = useCallback(
    (change: (old: Item[]) => Item[] | null) => {
      if (!latest.current.writable) {
        return;
      }
      const next = change(itemsRef.current);
      if (next === null) {
        setFull(true);
        return;
      }
      setFull(false);
      changes.current += 1;
      show(next);
      writes.current = writes.current
        .then(() => writeItems(userId, attemptId, next))
        .then(() => {
          sync.changed();
        })
        .catch(() => undefined);
    },
    [userId, attemptId, sync, show],
  );

  const highlight = useCallback(
    (questionId: string, spans: readonly Span[]) => {
      apply((old) => {
        let list: Item[] | null = old;
        for (const span of spans) {
          list = list === null ? null : addHighlight(list, questionId, span.start, span.end);
        }
        return list;
      });
    },
    [apply],
  );

  const adopt = useCallback(
    async (server: Annotations) => {
      const seen = changes.current;
      await writes.current;
      const stored = await adoptServer(userId, attemptId, server);
      if (changes.current === seen) {
        show(stored.items);
      }
      if (stored.dirty) {
        void sync.retryNow();
      }
    },
    [userId, attemptId, show, sync],
  );

  const flush = useCallback(
    async (limitMs: number) => {
      await writes.current;
      await Promise.race([
        sync.flush().catch(() => undefined),
        new Promise<void>((resolve) => setTimeout(resolve, limitMs)),
      ]);
    },
    [sync],
  );

  // The first read of the server's list; the device list wins when it has unsent changes.
  useEffect(() => {
    let current = true;
    api.getAttemptAnnotations(attemptId).then(
      (server) => {
        if (current) {
          void adopt(server);
        }
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [api, attemptId, adopt]);

  return {
    items,
    full,
    highlight,
    clearHighlights: useCallback(
      (questionId) => {
        apply((old) => clearHighlights(old, questionId));
      },
      [apply],
    ),
    setMark: useCallback(
      (ids, on) => {
        apply((old) => setMarks(old, ids, on));
      },
      [apply],
    ),
    setNote: useCallback(
      (questionId, text) => {
        apply((old) => setNote(old, questionId, text));
      },
      [apply],
    ),
    adopt,
    flush,
    flushNow: useCallback(() => {
      void sync.flush({ keepalive: true });
    }, [sync]),
    resume: useCallback(() => {
      void sync.resume();
    }, [sync]),
  };
}
