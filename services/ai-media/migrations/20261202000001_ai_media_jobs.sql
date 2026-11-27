-- Background jobs: what was asked, the AI profile it was accepted with, and how each run went.
-- A job row holds the request; a result is a new row and is never overwritten.

CREATE TABLE jobs (
    id uuid PRIMARY KEY,
    kind text NOT NULL,
    priority text NOT NULL,
    state text NOT NULL,
    requested_by text NOT NULL,
    user_id uuid,
    resource_type text NOT NULL,
    resource_id uuid NOT NULL,
    dedupe_key text,
    idempotency_key uuid NOT NULL,
    request_hash bytea NOT NULL,
    input jsonb NOT NULL,
    profile_version integer,
    profile jsonb,
    trace_id text NOT NULL,
    attempts integer NOT NULL DEFAULT 0,
    max_attempts integer NOT NULL DEFAULT 3,
    run_after timestamptz NOT NULL,
    locked_by text,
    lease_until timestamptz,
    step text,
    progress integer NOT NULL DEFAULT 0,
    code text,
    retryable boolean,
    created_at timestamptz NOT NULL,
    started_at timestamptz,
    finished_at timestamptz,
    CONSTRAINT jobs_state_check CHECK (state IN ('queued', 'running', 'succeeded', 'failed', 'cancelled')),
    CONSTRAINT jobs_priority_check CHECK (priority IN ('now', 'minutes', 'night')),
    CONSTRAINT jobs_progress_check CHECK (progress BETWEEN 0 AND 100),
    CONSTRAINT jobs_attempts_check CHECK (attempts >= 0 AND attempts <= max_attempts),
    CONSTRAINT jobs_profile_check CHECK ((profile IS NULL) = (profile_version IS NULL))
);

CREATE UNIQUE INDEX jobs_idempotency_key ON jobs (requested_by, idempotency_key);
CREATE UNIQUE INDEX jobs_live_dedupe_key ON jobs (requested_by, kind, dedupe_key)
    WHERE dedupe_key IS NOT NULL AND state IN ('queued', 'running');
CREATE INDEX jobs_claim_idx ON jobs (run_after, id) WHERE state IN ('queued', 'running');
CREATE INDEX jobs_user_idx ON jobs (user_id, created_at) WHERE user_id IS NOT NULL;

CREATE TABLE job_results (
    job_id uuid NOT NULL REFERENCES jobs (id),
    version integer NOT NULL,
    schema text NOT NULL,
    meta jsonb NOT NULL,
    output jsonb,
    warnings jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (job_id, version),
    CONSTRAINT job_results_version_check CHECK (version >= 1)
);

CREATE TABLE job_attempts (
    job_id uuid NOT NULL REFERENCES jobs (id),
    attempt integer NOT NULL,
    started_at timestamptz NOT NULL,
    finished_at timestamptz,
    code text,
    PRIMARY KEY (job_id, attempt)
);
