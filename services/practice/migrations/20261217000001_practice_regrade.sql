-- Regrading after the learner corrected an answer key: the inbox of corrections, what was done
-- for each attempt, and the correction a regrade came from. Additive: nothing is dropped.

CREATE TABLE regrade_requests (
    correction_id uuid PRIMARY KEY,         -- the id content gave the correction
    user_id uuid NOT NULL,                  -- the learner who corrected
    version_id uuid NOT NULL,
    question_id uuid NOT NULL,
    state text NOT NULL DEFAULT 'pending',
    code text,                              -- why a request is failed or ignored
    attempts integer NOT NULL DEFAULT 0,    -- failed tries so far
    retry_at timestamptz NOT NULL,          -- not looked at before this time
    after_attempt uuid,                     -- keyset cursor: attempts up to this id were looked at
    received_at timestamptz NOT NULL,
    finished_at timestamptz,
    CONSTRAINT regrade_requests_state_check CHECK (
        state IN ('pending', 'done', 'failed', 'ignored')
    )
);

CREATE INDEX regrade_requests_due_idx ON regrade_requests (retry_at) WHERE state = 'pending';

-- One row for each (attempt, correction) already looked at; written in the transaction of the
-- new grade, so a correction is never applied twice to an attempt.
CREATE TABLE attempt_regrades (
    attempt_id uuid NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
    correction_id uuid NOT NULL,
    outcome text NOT NULL,
    grade_version integer,                  -- the grade a regrade added
    created_at timestamptz NOT NULL,
    CONSTRAINT attempt_regrades_pkey PRIMARY KEY (attempt_id, correction_id),
    CONSTRAINT attempt_regrades_outcome_check CHECK (outcome IN ('regraded', 'unchanged'))
);

ALTER TABLE attempt_grades ADD COLUMN correction_id uuid;   -- set only on a regrade
