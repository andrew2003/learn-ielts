/**
 * One row for every operation under `/api/v1` that has an id in its path.
 *
 * - `test`: the title of the test in `tests/e2e/api/*.spec.ts` that proves user A gets a `404`
 *   (and changes nothing) with an id that belongs to user B.
 * - `deferred`: the code of the task that brings the service; use it while the service is not live.
 *
 * A new operation with an id in any `packages/api/openapi/*.yaml` is not covered until it has a row here.
 */
export type AccessRow =
  | { operation: string; test: string; deferred?: undefined }
  | { operation: string; deferred: string; test?: undefined };

export const ACCESS_ROWS: readonly AccessRow[] = [
  {
    operation: "DELETE /api/v1/me/devices/{device_id}",
    test: "f10_r03_a_deleting_b_device_gets_404_and_b_is_untouched",
  },
  { operation: "POST /api/v1/uploads/{upload_id}/complete", deferred: "T-1-25" },
  { operation: "GET /api/v1/uploads/{upload_id}", deferred: "T-1-25" },
  { operation: "DELETE /api/v1/uploads/{upload_id}", deferred: "T-1-25" },
  { operation: "GET /api/v1/imports/{import_id}", deferred: "T-1-26" },
  { operation: "GET /api/v1/imports/{import_id}/detected-tests", deferred: "T-1-26" },
  { operation: "POST /api/v1/imports/{import_id}/select-tests", deferred: "T-1-26" },
  { operation: "PUT /api/v1/imports/{import_id}/audio-map", deferred: "T-1-26" },
  { operation: "GET /api/v1/imports/{import_id}/pages/{n}", deferred: "T-1-26" },
  { operation: "GET /api/v1/imports/{import_id}/sections/{skill}", deferred: "T-1-26" },
  { operation: "PATCH /api/v1/imports/{import_id}/sections/{skill}", deferred: "T-1-26" },
  { operation: "POST /api/v1/imports/{import_id}/sections/{skill}/undo", deferred: "T-1-26" },
  { operation: "POST /api/v1/imports/{import_id}/retry", deferred: "T-1-26" },
  { operation: "POST /api/v1/imports/{import_id}/complete", deferred: "T-1-26" },
  { operation: "DELETE /api/v1/imports/{import_id}", deferred: "T-1-26" },
  { operation: "GET /api/v1/test-sets/{test_set_id}", deferred: "T-1-27" },
  { operation: "GET /api/v1/tests/{test_id}", deferred: "T-1-27" },
];
