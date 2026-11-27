import { ApiError, NetworkError, toApiError } from "./errors";

export interface Settled<T> {
  data?: T;
  error?: unknown;
  response: Response;
}

export async function unwrap<T>(pending: Promise<Settled<T>>): Promise<T> {
  let settled: Settled<T>;
  try {
    settled = await pending;
  } catch (cause) {
    if (cause instanceof ApiError) {
      throw cause;
    }
    throw new NetworkError(cause);
  }
  if (settled.response.ok) {
    return settled.data as T;
  }
  throw toApiError(settled.response, settled.error);
}
