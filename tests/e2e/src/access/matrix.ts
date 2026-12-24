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
  {
    operation: "POST /api/v1/uploads/{upload_id}/complete",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "GET /api/v1/uploads/{upload_id}",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "DELETE /api/v1/uploads/{upload_id}",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "GET /api/v1/imports/{import_id}",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "GET /api/v1/imports/{import_id}/detected-tests",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "POST /api/v1/imports/{import_id}/select-tests",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "GET /api/v1/imports/{import_id}/audio-map",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "PUT /api/v1/imports/{import_id}/audio-map",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  { operation: "GET /api/v1/imports/{import_id}/pages/{n}", deferred: "T-1-42" },
  {
    operation: "GET /api/v1/imports/{import_id}/sections/{skill}",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "PATCH /api/v1/imports/{import_id}/sections/{skill}",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "POST /api/v1/imports/{import_id}/sections/{skill}/undo",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "POST /api/v1/imports/{import_id}/retry",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "POST /api/v1/imports/{import_id}/complete",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "DELETE /api/v1/imports/{import_id}",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "GET /api/v1/test-sets/{test_set_id}",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  {
    operation: "GET /api/v1/tests/{test_id}",
    test: "f01_r19_matrix_rows_for_content_have_tests",
  },
  { operation: "PATCH /api/v1/tests/{test_id}", deferred: "T-2-26" },
  { operation: "DELETE /api/v1/tests/{test_id}", deferred: "T-2-26" },
  { operation: "POST /api/v1/trash/tests/{test_id}/restore", deferred: "T-2-26" },
  { operation: "GET /api/v1/jobs/{job_id}", deferred: "T-1-42" },
  { operation: "POST /api/v1/jobs/{job_id}/cancel", deferred: "T-1-42" },
  { operation: "GET /api/v1/attempts/{attempt_id}", deferred: "T-1-52" },
  { operation: "GET /api/v1/attempts/{attempt_id}/content", deferred: "T-1-52" },
  { operation: "POST /api/v1/attempts/{attempt_id}/claim", deferred: "T-1-53" },
  { operation: "PATCH /api/v1/attempts/{attempt_id}/responses", deferred: "T-1-53" },
  { operation: "GET /api/v1/attempts/{attempt_id}/annotations", deferred: "T-1-53" },
  { operation: "PUT /api/v1/attempts/{attempt_id}/annotations", deferred: "T-1-53" },
  { operation: "POST /api/v1/attempts/{attempt_id}/events", deferred: "T-1-56" },
  { operation: "POST /api/v1/attempts/{attempt_id}/heartbeat", deferred: "T-1-56" },
  { operation: "POST /api/v1/attempts/{attempt_id}/leave", deferred: "T-1-56" },
  { operation: "POST /api/v1/attempts/{attempt_id}/submit", deferred: "T-1-55" },
  { operation: "GET /api/v1/attempts/{attempt_id}/result", deferred: "T-1-57" },
  { operation: "POST /api/v1/attempts/{attempt_id}/reveal", deferred: "T-2-20" },
  { operation: "POST /api/v1/attempts/{attempt_id}/retake", deferred: "T-2-22" },
  // The learning service: one test walks every call with an id of another learner.
  {
    operation: "GET /api/v1/attempts/{attempt_id}/diagnoses",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "GET /api/v1/attempts/{attempt_id}/diagnoses/{question_id}",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "POST /api/v1/attempts/{attempt_id}/diagnoses/{question_id}",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "POST /api/v1/attempts/{attempt_id}/diagnoses/{question_id}/suggestion",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "GET /api/v1/listening/sections/{section_id}/transcript",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "POST /api/v1/listening/sections/{section_id}/translations",
    deferred: "T-2-36",
  },
  {
    operation: "GET /api/v1/error-patterns/{pattern_id}",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "POST /api/v1/error-patterns/{pattern_id}/status",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "PATCH /api/v1/errors/{error_id}",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "POST /api/v1/errors/{error_id}/dispute",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  {
    operation: "DELETE /api/v1/errors/{error_id}/dispute",
    test: "f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors",
  },
  { operation: "PUT /api/v1/questions/{question_id}/answer-override", deferred: "T-2-23" },
  { operation: "DELETE /api/v1/questions/{question_id}/answer-override", deferred: "T-2-23" },
  { operation: "GET /api/v1/questions/{question_id}/answer-history", deferred: "T-2-23" },
  { operation: "GET /api/v1/sections/{section_id}/transcript", deferred: "T-2-28" },
  { operation: "PATCH /api/v1/sections/{section_id}/transcript", deferred: "T-2-28" },
  // The 404 for another person's import or slot is proved in services/content/tests/t2_31_bad_files.rs
  // (f01_r09_same_bytes_or_wrong_kind_is_refused). The web unit that adds the "replace file" button
  // replaces this row with a real A/B test.
  { operation: "PUT /api/v1/imports/{import_id}/files/{slot}", deferred: "T-2-31" },
  // The 404 for another person's import is proved in services/content/tests/t2_31_whole_exam.rs
  // (f01_r22_a_wrong_page_can_be_moved_back).
  { operation: "PATCH /api/v1/imports/{import_id}/originals", deferred: "T-2-31" },
  // Vocabulary: one test walks every call with an id of another learner.
  {
    operation: "GET /api/v1/cards/{card_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "PATCH /api/v1/cards/{card_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "DELETE /api/v1/cards/{card_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/cards/{card_id}/restore",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/cards/{card_id}/contexts",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/cards/{card_id}/state",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/cards/{card_id}/verify-cambridge",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/cards/{card_id}/autofill",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "GET /api/v1/cards/{card_id}/clips",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/cards/imports/{import_id}/commit",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  // `kind` is not a record id, but the guard counts every path parameter.
  {
    operation: "POST /api/v1/games/{kind}/rounds",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "GET /api/v1/decks/{deck_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "PATCH /api/v1/decks/{deck_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "DELETE /api/v1/decks/{deck_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/decks/{deck_id}/add",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "GET /api/v1/collocations/{collocation_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "PATCH /api/v1/collocations/{collocation_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "DELETE /api/v1/collocations/{collocation_id}",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/collocations/{collocation_id}/restore",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  {
    operation: "POST /api/v1/collocations/sessions/{session_id}/answers",
    test: "f07_r01_r14_user_b_cannot_reach_user_a_vocabulary",
  },
  // A lesson and a report act on shared content: there only an unknown id is a `404`.
  {
    operation: "GET /api/v1/grammar/topics/{topic_code}/lesson",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "GET /api/v1/grammar/sessions/{session_id}",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "PATCH /api/v1/grammar/sessions/{session_id}",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "POST /api/v1/grammar/sessions/{session_id}/answers",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "POST /api/v1/grammar/answers/{answer_id}/dispute",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "DELETE /api/v1/grammar/answers/{answer_id}/dispute",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "POST /api/v1/grammar/exercises/{exercise_id}/report",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "POST /api/v1/daily-session/items/{item_id}/progress",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "GET /api/v1/guided-sessions/{session_id}",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  {
    operation: "PATCH /api/v1/guided-sessions/{session_id}",
    test: "f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records",
  },
  // Calls of moderators: any other signed-in person gets a `403`, whatever the id.
  {
    operation: "GET /api/v1/admin/content/queue/{item_id}",
    test: "f14_r08_a_learner_gets_403_on_admin_content_calls",
  },
  {
    operation: "POST /api/v1/admin/content/queue/{item_id}/claim",
    test: "f14_r08_a_learner_gets_403_on_admin_content_calls",
  },
  {
    operation: "POST /api/v1/admin/content/queue/{item_id}/decision",
    test: "f14_r08_a_learner_gets_403_on_admin_content_calls",
  },
  {
    operation: "POST /api/v1/admin/content/tests/{test_id}/takedown",
    test: "f14_r08_a_learner_gets_403_on_admin_content_calls",
  },
  {
    operation: "POST /api/v1/admin/content/tests/{test_id}/restore",
    test: "f14_r08_a_learner_gets_403_on_admin_content_calls",
  },
  // Slice 5: nothing answers yet. `skill` is not a record id, but the guard counts every path parameter.
  { operation: "GET /api/v1/progress/skills/{skill}", deferred: "T-5-13" },
  { operation: "GET /api/v1/reports/{report_id}", deferred: "T-5-16" },
  // Served, and user B's 404 is proved in services/learning/tests/t5_06_notify.rs. No public call
  // gives a notification id before the inbox, so the end-to-end row waits for it.
  { operation: "POST /api/v1/notifications/{notification_id}/snooze", deferred: "T-5-07" },
  {
    operation: "GET /api/v1/admin/users/{user_id}",
    test: "f14_r08_a_learner_gets_403_on_admin_user_calls",
  },
  {
    operation: "POST /api/v1/admin/users/{user_id}/lock",
    test: "f14_r08_a_learner_gets_403_on_admin_user_calls",
  },
  {
    operation: "POST /api/v1/admin/users/{user_id}/unlock",
    test: "f14_r08_a_learner_gets_403_on_admin_user_calls",
  },
  {
    operation: "PUT /api/v1/admin/users/{user_id}/roles",
    test: "f14_r08_a_learner_gets_403_on_admin_user_calls",
  },
  {
    operation: "PUT /api/v1/admin/users/{user_id}/groups",
    test: "f14_r08_a_learner_gets_403_on_admin_user_calls",
  },
  {
    operation: "PATCH /api/v1/admin/groups/{group_id}",
    test: "f14_r08_a_learner_gets_403_on_admin_user_calls",
  },
  {
    operation: "DELETE /api/v1/admin/groups/{group_id}",
    test: "f14_r08_a_learner_gets_403_on_admin_user_calls",
  },
  {
    operation: "GET /api/v1/admin/ai/tasks/{task}/profiles",
    test: "f14_r07_a_learner_gets_403_on_admin_ai_calls",
  },
  {
    operation: "POST /api/v1/admin/ai/tasks/{task}/profiles",
    test: "f14_r07_a_learner_gets_403_on_admin_ai_calls",
  },
  {
    operation: "POST /api/v1/admin/ai/tasks/{task}/profiles/{version}/advance",
    test: "f14_r07_a_learner_gets_403_on_admin_ai_calls",
  },
  {
    operation: "POST /api/v1/admin/ai/tasks/{task}/profiles/{version}/discard",
    test: "f14_r07_a_learner_gets_403_on_admin_ai_calls",
  },
  {
    operation: "GET /api/v1/admin/ai/tasks/{task}/profiles/{version}/impact",
    test: "f14_r07_a_learner_gets_403_on_admin_ai_calls",
  },
  {
    operation: "POST /api/v1/admin/ai/tasks/{task}/rollback",
    test: "f14_r07_a_learner_gets_403_on_admin_ai_calls",
  },
  {
    operation: "PUT /api/v1/admin/ai/tasks/{task}/fallback",
    test: "f14_r07_a_learner_gets_403_on_admin_ai_calls",
  },
];
