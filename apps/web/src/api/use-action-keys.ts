import { useCallback, useRef } from "react";

import { ApiError, NetworkError } from "./errors";
import { uuidv7 } from "./uuid";

/** A failure after which the same request may be sent again with the same key. */
export const isTransient = (error: unknown): boolean =>
  error instanceof NetworkError ||
  (error instanceof ApiError && (error.status >= 500 || error.status === 429));

export type SendOnce = <T>(action: string, send: (key: string) => Promise<T>) => Promise<T>;

/** One idempotency key per user action, kept until the server has given a definite answer. */
export function useActionKeys(): SendOnce {
  const keys = useRef(new Map<string, string>());
  return useCallback(async <T>(action: string, send: (key: string) => Promise<T>): Promise<T> => {
    const key = keys.current.get(action) ?? uuidv7();
    keys.current.set(action, key);
    try {
      const answer = await send(key);
      keys.current.delete(action);
      return answer;
    } catch (error) {
      if (!isTransient(error)) {
        keys.current.delete(action);
      }
      throw error;
    }
  }, []);
}
