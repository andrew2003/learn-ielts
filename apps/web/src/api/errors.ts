export interface FieldError {
  field: string;
  code: string;
}

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly traceId: string | undefined;
  readonly retryAfterSeconds: number | undefined;
  readonly errors: FieldError[];
  readonly existingImportId: string | undefined;
  readonly attemptId: string | undefined;

  constructor(init: {
    status: number;
    code: string;
    traceId?: string | undefined;
    retryAfterSeconds?: number | undefined;
    errors?: FieldError[] | undefined;
    existingImportId?: string | undefined;
    attemptId?: string | undefined;
  }) {
    super(`${String(init.status)} ${init.code}`);
    this.name = "ApiError";
    this.status = init.status;
    this.code = init.code;
    this.traceId = init.traceId;
    this.retryAfterSeconds = init.retryAfterSeconds;
    this.errors = init.errors ?? [];
    this.existingImportId = init.existingImportId;
    this.attemptId = init.attemptId;
  }
}

export class NetworkError extends Error {
  constructor(cause?: unknown) {
    super("The network request failed.", { cause });
    this.name = "NetworkError";
  }
}

/** The connection is gone and this device holds nothing to show instead. */
export class NotDownloadedError extends NetworkError {
  constructor() {
    super();
    this.name = "NotDownloadedError";
  }
}

interface ProblemBody {
  code?: unknown;
  trace_id?: unknown;
  errors?: unknown;
  existing_import_id?: unknown;
  attempt_id?: unknown;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function fieldErrors(value: unknown): FieldError[] {
  if (!Array.isArray(value)) {
    return [];
  }
  const out: FieldError[] = [];
  for (const item of value as unknown[]) {
    if (isRecord(item) && typeof item["field"] === "string" && typeof item["code"] === "string") {
      out.push({ field: item["field"], code: item["code"] });
    }
  }
  return out;
}

export function toApiError(response: Response, body: unknown): ApiError {
  const problem: ProblemBody = isRecord(body) ? body : {};
  const retryAfter = Number(response.headers.get("Retry-After"));
  return new ApiError({
    status: response.status,
    code: typeof problem.code === "string" ? problem.code : "UNKNOWN",
    traceId: typeof problem.trace_id === "string" ? problem.trace_id : undefined,
    retryAfterSeconds: Number.isFinite(retryAfter) && retryAfter > 0 ? retryAfter : undefined,
    errors: fieldErrors(problem.errors),
    existingImportId:
      typeof problem.existing_import_id === "string" ? problem.existing_import_id : undefined,
    attemptId: typeof problem.attempt_id === "string" ? problem.attempt_id : undefined,
  });
}
