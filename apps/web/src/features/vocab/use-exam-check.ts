import { useEffect, useRef } from "react";

import { useApi } from "../../api/context";
import { isExamError } from "./query";

/** Asks once on each return to the page whether an exam has started in the meantime. */
export function useExamCheck(games: boolean, onLocked: () => void): void {
  const api = useApi();
  const latest = useRef(onLocked);
  latest.current = onLocked;
  useEffect(() => {
    const check = () => {
      if (document.visibilityState !== "visible") {
        return;
      }
      api.getReviewQueue(games).catch((error: unknown) => {
        if (isExamError(error)) {
          latest.current();
        }
      });
    };
    document.addEventListener("visibilitychange", check);
    return () => {
      document.removeEventListener("visibilitychange", check);
    };
  }, [api, games]);
}
