-- The Listening level of a learner and the requests for AI lessons made for them. Both hold the
-- learner's id and are deleted by `user_id` when an account is erased. No answer of the placement
-- check is kept: the three answers decide the level and are dropped.

CREATE TABLE listening_levels (
    user_id uuid PRIMARY KEY,
    level smallint NOT NULL CHECK (level BETWEEN 1 AND 4),
    reason text NOT NULL CHECK (reason IN ('PLACED', 'SKIPPED')),
    placed_at timestamptz NOT NULL
);

-- One request for an AI lesson. The unique partial index lets only one be in flight per learner
-- and level, so parallel calls make one job.
CREATE TABLE lesson_requests (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    level smallint NOT NULL CHECK (level BETWEEN 1 AND 4),
    state text NOT NULL CHECK (state IN ('requested', 'stored', 'failed', 'expired')),
    job_id uuid,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE UNIQUE INDEX lesson_requests_one_in_flight_idx
    ON lesson_requests (user_id, level) WHERE state = 'requested';
CREATE INDEX lesson_requests_user_created_idx ON lesson_requests (user_id, created_at);
