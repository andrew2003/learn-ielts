-- Attempts of the exam room: one row per attempt, its single-writer lease, the log of every state
-- change and the idempotency keys of the writes. `learning` reads the times and durations of
-- this table in slice 2 (through an internal call, never through this schema).

CREATE TABLE attempts (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,                  -- the owner; every query filters on it
    mode text NOT NULL,
    skill text NOT NULL,
    state text NOT NULL,
    resume_state text,                      -- where `interrupted` goes back to; null otherwise
    section_id uuid NOT NULL,               -- from the content snapshot
    version_id uuid NOT NULL,               -- the version the attempt was made from; never changes
    test_id uuid NOT NULL,
    version integer NOT NULL DEFAULT 0,     -- highest `seq` of an applied answer op
    created_at timestamptz NOT NULL,
    sound_check_passed_at timestamptz,
    audio_ready_at timestamptz,
    started_at timestamptz,                 -- the exam started (state `listening`)
    audio_ended_at timestamptz,
    submitted_at timestamptz,               -- submitted by the user or closed by the clock
    graded_at timestamptz,
    deadline_at timestamptz,                -- set by the clock task; null until it runs
    submit_reason text,
    interruption_count integer NOT NULL DEFAULT 0,
    interrupted_total_ms bigint NOT NULL DEFAULT 0,   -- milliseconds, whole attempt
    flags text[] NOT NULL DEFAULT '{}',
    lease_hash bytea NOT NULL,              -- SHA-256 of the lease token; the token is never stored
    lease_device_name text NOT NULL,
    lease_claimed_at timestamptz NOT NULL,
    lease_last_seen_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT attempts_mode_check CHECK (mode IN ('exam', 'practice')),
    CONSTRAINT attempts_skill_check CHECK (skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT attempts_state_check CHECK (
        state IN ('created', 'sound_check', 'listening', 'review_2min', 'submitted', 'graded',
                  'interrupted', 'expired')
    ),
    CONSTRAINT attempts_resume_state_check CHECK (
        resume_state IS NULL OR resume_state IN ('listening', 'review_2min')
    ),
    CONSTRAINT attempts_submit_reason_check CHECK (
        submit_reason IS NULL OR submit_reason IN ('user', 'timeout')
    ),
    CONSTRAINT attempts_version_check CHECK (version >= 0),
    CONSTRAINT attempts_interruptions_check CHECK (
        interruption_count >= 0 AND interrupted_total_ms >= 0
    ),
    CONSTRAINT attempts_lease_hash_check CHECK (octet_length(lease_hash) = 32),
    CONSTRAINT attempts_device_name_check CHECK (char_length(lease_device_name) BETWEEN 1 AND 100)
);

-- The attempts of a user, newest first.
CREATE INDEX attempts_user_created_idx ON attempts (user_id, created_at DESC, id DESC);

-- One open exam per user. A race between two creates is decided here.
CREATE UNIQUE INDEX attempts_one_open_exam_key ON attempts (user_id)
    WHERE mode = 'exam' AND state NOT IN ('submitted', 'graded', 'expired');

-- Append-only log of what happened to an attempt.
CREATE TABLE attempt_transitions (
    attempt_id uuid NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
    seq integer NOT NULL,                   -- 1, 2, 3 ... per attempt
    from_state text NOT NULL,
    to_state text NOT NULL,
    event text NOT NULL,
    at timestamptz NOT NULL,
    CONSTRAINT attempt_transitions_pkey PRIMARY KEY (attempt_id, seq)
);

CREATE TABLE idempotency_keys (
    scope uuid NOT NULL,
    method text NOT NULL,
    path text NOT NULL,
    key uuid NOT NULL,
    request_hash bytea NOT NULL,
    state text NOT NULL,
    status integer,
    body jsonb,
    created_at timestamptz NOT NULL,
    CONSTRAINT idempotency_keys_pkey PRIMARY KEY (scope, method, path, key),
    CONSTRAINT idempotency_keys_state_check CHECK (state IN ('in_progress', 'done'))
);

CREATE INDEX idempotency_keys_created_idx ON idempotency_keys (created_at);
