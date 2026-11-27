import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useRef, useState } from "react";

import { useApi } from "../../../api/context";
import { ApiError } from "../../../api/errors";
import { uuidv7 } from "../../../api/uuid";
import { importKey } from "../TestChoice";
import { sectionKey } from "./section-key";

export type FinishPhase = "closed" | "choosing" | "sending" | "done";
/** What the page tells the user next to the button, after the dialog is closed. */
export type FinishNotice = "COPYRIGHT_BLOCKED" | "NOT_READY";
/** What the dialog tells the user inside it. */
export type FinishProblem = "NOT_AVAILABLE" | "RETRY" | "other";

export interface Finish {
  phase: FinishPhase;
  problem: FinishProblem | null;
  notice: FinishNotice | null;
  /** The import is not the caller's: the page shows "not found". */
  gone: boolean;
  testIds: string[];
  acknowledged: boolean;
  setAcknowledged: (value: boolean) => void;
  open: () => void;
  close: () => void;
  confirm: (pending: number) => void;
}

/** One finish request at a time; the key of a request that may not have arrived is kept for the retry. */
export function useFinish(importId: string): Finish {
  const api = useApi();
  const queryClient = useQueryClient();
  const [phase, setPhase] = useState<FinishPhase>("closed");
  const [problem, setProblem] = useState<FinishProblem | null>(null);
  const [notice, setNotice] = useState<FinishNotice | null>(null);
  const [gone, setGone] = useState(false);
  const [testIds, setTestIds] = useState<string[]>([]);
  const [acknowledged, setAcknowledged] = useState(false);
  const key = useRef<string | null>(null);
  const busy = useRef(false);

  const open = useCallback(() => {
    setNotice(null);
    setProblem(null);
    setAcknowledged(false);
    setPhase("choosing");
  }, []);

  const close = useCallback(() => {
    if (!busy.current) {
      setPhase("closed");
    }
  }, []);

  const confirm = useCallback(
    (pending: number) => {
      if (busy.current) {
        return;
      }
      busy.current = true;
      setProblem(null);
      setPhase("sending");
      key.current ??= uuidv7();
      const sentKey = key.current;
      void (async () => {
        try {
          const answer = await api.completeImport(
            importId,
            { visibility: "private", confirm_warnings: pending > 0 },
            sentKey,
          );
          key.current = null;
          setTestIds(answer.test_ids);
          void queryClient.invalidateQueries({ queryKey: importKey(importId) });
          setPhase("done");
        } catch (error) {
          if (!(error instanceof ApiError) || error.status >= 500) {
            setProblem("RETRY");
            setPhase("choosing");
            return;
          }
          key.current = null;
          if (error.status === 404) {
            setGone(true);
            setPhase("closed");
          } else if (error.status === 409 || error.code === "NOT_READY") {
            setNotice("NOT_READY");
            setPhase("closed");
          } else if (error.code === "COPYRIGHT_BLOCKED") {
            setNotice("COPYRIGHT_BLOCKED");
            setPhase("closed");
          } else if (error.code === "WARNINGS_NOT_CONFIRMED") {
            try {
              queryClient.setQueryData(
                sectionKey(importId, "listening"),
                await api.getImportSection(importId, "listening"),
              );
            } catch {
              setProblem("other");
            }
            setAcknowledged(false);
            setPhase("choosing");
          } else {
            const refused = [error, ...error.errors].some(
              (entry) =>
                entry.code === "NOT_AVAILABLE" &&
                (entry instanceof ApiError || entry.field === "visibility"),
            );
            setProblem(refused ? "NOT_AVAILABLE" : "other");
            setPhase("choosing");
          }
        } finally {
          busy.current = false;
        }
      })();
    },
    [api, importId, queryClient],
  );

  return {
    phase,
    problem,
    notice,
    gone,
    testIds,
    acknowledged,
    setAcknowledged,
    open,
    close,
    confirm,
  };
}
