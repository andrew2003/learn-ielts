import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";

/** One Idempotency-Key per intent: a retry of the same body reuses it while the outcome is unknown. */
export function intentKeys() {
  const keys = new Map<string, string>();
  return async function write<T>(body: unknown, run: (key: string) => Promise<T>): Promise<T> {
    const id = JSON.stringify(body);
    const key = keys.get(id) ?? uuidv7();
    keys.set(id, key);
    try {
      const result = await run(key);
      keys.delete(id);
      return result;
    } catch (error) {
      if (error instanceof ApiError && error.status < 500) {
        keys.delete(id);
      }
      throw error;
    }
  };
}
