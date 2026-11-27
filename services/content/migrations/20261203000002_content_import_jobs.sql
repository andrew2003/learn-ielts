-- The jobs the import driver asked ai-media for, one row per job, so a crash between "ask" and
-- "remember the answer" repeats the ask and gets the same job back. No page text, answer or
-- transcript is kept here.

CREATE TABLE import_jobs (
    id uuid PRIMARY KEY,
    import_id uuid NOT NULL,
    step text NOT NULL,
    attempt integer NOT NULL,
    input_hash bytea NOT NULL,
    phase text NOT NULL,
    scope text NOT NULL,
    kind text NOT NULL,
    job_id uuid,
    state text NOT NULL,
    code text,
    retryable boolean,
    created_at timestamptz NOT NULL,
    finished_at timestamptz,
    CONSTRAINT import_jobs_state_check CHECK (state IN ('new', 'waiting', 'done', 'failed')),
    CONSTRAINT import_jobs_attempt_check CHECK (attempt >= 1),
    CONSTRAINT import_jobs_code_check CHECK (code IS NULL OR char_length(code) <= 60),
    CONSTRAINT import_jobs_import_fkey FOREIGN KEY (import_id) REFERENCES imports (id) ON DELETE CASCADE,
    CONSTRAINT import_jobs_key UNIQUE (import_id, step, attempt, phase, scope)
);

CREATE UNIQUE INDEX import_jobs_job_key ON import_jobs (job_id) WHERE job_id IS NOT NULL;

-- An end-of-job event that arrives before the driver wrote the job id of its row waits here.
CREATE TABLE import_job_events (
    job_id uuid PRIMARY KEY,
    import_id uuid NOT NULL,
    kind text NOT NULL,
    outcome text NOT NULL,
    code text,
    retryable boolean,
    received_at timestamptz NOT NULL,
    CONSTRAINT import_job_events_outcome_check CHECK (outcome IN ('done', 'failed')),
    CONSTRAINT import_job_events_import_fkey FOREIGN KEY (import_id) REFERENCES imports (id) ON DELETE CASCADE
);

ALTER TABLE import_pages ADD COLUMN role text;
ALTER TABLE import_pages ADD COLUMN clean_key text;
ALTER TABLE import_pages ADD COLUMN has_qr boolean NOT NULL DEFAULT false;
ALTER TABLE import_pages ADD CONSTRAINT import_pages_role_check CHECK (
    role IS NULL OR role IN ('cover', 'insert', 'listening_questions', 'listening_answers',
                             'listening_transcript', 'other')
);
