/** A status that any failed request of the page may answer, or a status only together with one problem code. */
export type AllowedFailure = number | { status: number; code: string };

export interface FailedResponse {
  status: number;
  method: string;
  path: string;
  /** The `code` of an `application/problem+json` body, when the body was one. */
  code: string | undefined;
}

/**
 * The reply to a heartbeat, event or save that was on its way while the page submitted the
 * attempt itself. The room treats it as "closed"; only pages that submit allow it.
 */
export const AFTER_OWN_SUBMIT = { status: 409, code: "ALREADY_SUBMITTED" } as const;

export function isAllowedFailure(
  failure: FailedResponse,
  allowed: readonly AllowedFailure[],
): boolean {
  return allowed.some((entry) =>
    typeof entry === "number"
      ? entry === failure.status
      : entry.status === failure.status && entry.code === failure.code,
  );
}

export function problemCode(body: string): string | undefined {
  let parsed: unknown;
  try {
    parsed = JSON.parse(body);
  } catch {
    return undefined;
  }
  if (typeof parsed !== "object" || parsed === null) {
    return undefined;
  }
  const code = (parsed as Record<string, unknown>)["code"];
  return typeof code === "string" ? code : undefined;
}

export function describeFailure(failure: FailedResponse): string {
  const code = failure.code ?? "(no problem code)";
  return `response ${String(failure.status)} ${failure.method} ${failure.path} ${code}`;
}
