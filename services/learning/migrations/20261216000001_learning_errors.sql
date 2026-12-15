-- The error log and the diagnosis of the learning service. Every table holds the owner in
-- `user_id` and every query filters on it. Answers and keys (`given`, `correct`, `user_answer`)
-- are never logged and never put in an event.

-- Inbox of the grading events of `practice`. Append-only: only `applied_at` is set later, by the
-- code that makes error rows from it. A replay (same event, or same attempt and grade version
-- under a new event id) leaves one row.
CREATE TABLE graded_events (
    event_id uuid PRIMARY KEY,
    kind text NOT NULL,                     -- graded or regraded, from the subject of the event
    attempt_id uuid NOT NULL,
    user_id uuid NOT NULL,
    grade_version integer NOT NULL,
    correction_id uuid,                     -- set on regraded events
    skill text NOT NULL,
    mode text NOT NULL,
    section_ids uuid[] NOT NULL,
    raw integer NOT NULL,
    band numeric(2,1),
    flags text[] NOT NULL DEFAULT '{}',
    wrong_question_ids uuid[] NOT NULL DEFAULT '{}',
    occurred_at timestamptz NOT NULL,       -- when the event was made
    received_at timestamptz NOT NULL,
    applied_at timestamptz,                 -- null until the error rows were made from it
    CONSTRAINT graded_events_attempt_version_key UNIQUE (attempt_id, grade_version),
    CONSTRAINT graded_events_kind_check CHECK (kind IN ('graded', 'regraded')),
    CONSTRAINT graded_events_skill_check CHECK (skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT graded_events_mode_check CHECK (mode IN ('exam', 'practice')),
    CONSTRAINT graded_events_grade_version_check CHECK (grade_version >= 1),
    CONSTRAINT graded_events_raw_check CHECK (raw >= 0)
);

CREATE INDEX graded_events_user_attempt_idx ON graded_events (user_id, attempt_id);
CREATE INDEX graded_events_pending_idx ON graded_events (received_at) WHERE applied_at IS NULL;

-- One pattern per learner, skill, code and cause: the thing the learner works on (F09-R01).
CREATE TABLE error_patterns (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    skill text NOT NULL,
    code text NOT NULL,                     -- question type slug in upper case, or a grammar code
    cause text NOT NULL,
    status text NOT NULL DEFAULT 'new',
    status_changed_at timestamptz NOT NULL,
    fix_started_at timestamptz,
    fixed_at timestamptz,
    deferred_until timestamptz,
    first_seen_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT error_patterns_key UNIQUE (user_id, skill, code, cause),
    CONSTRAINT error_patterns_skill_check CHECK (skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT error_patterns_status_check CHECK (status IN ('new', 'fixing', 'stable', 'fixed', 'relapsed'))
);

-- One row per wrong answer ("Lần sai", F09-R06). The lists of causes and codes are code; the
-- database checks only their shape, so an old code stays valid when a list changes.
CREATE TABLE error_instances (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    pattern_id uuid REFERENCES error_patterns (id),
    skill text NOT NULL,
    attempt_id uuid NOT NULL,
    question_id uuid NOT NULL,
    question_number integer NOT NULL,
    part smallint,
    test_id uuid NOT NULL,
    section_id uuid NOT NULL,
    question_type text,
    mode text NOT NULL,
    given jsonb,                            -- the learner's answer; never logged
    correct jsonb,                          -- the key; never logged
    suggested_cause text,
    cause text,
    cause_by text NOT NULL DEFAULT 'system',
    code text,
    criterion text,                         -- IELTS criterion, for Writing and Speaking
    excluded_reason text,                   -- the five reasons of F09-R05
    disputed_at timestamptz,
    removed_at timestamptz,
    removed_reason text,                    -- the row stays for history and leaves the statistics
    occurred_at timestamptz NOT NULL,       -- when the attempt was graded
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT error_instances_attempt_question_key UNIQUE (attempt_id, question_id),
    CONSTRAINT error_instances_skill_check CHECK (skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT error_instances_mode_check CHECK (mode IN ('exam', 'practice')),
    CONSTRAINT error_instances_cause_by_check CHECK (cause_by IN ('system', 'ai', 'user')),
    CONSTRAINT error_instances_cause_shape_check CHECK (cause IS NULL OR cause ~ '^[A-Z][A-Z0-9_]*$'),
    CONSTRAINT error_instances_suggested_cause_shape_check CHECK (
        suggested_cause IS NULL OR suggested_cause ~ '^[A-Z][A-Z0-9_]*$'
    ),
    CONSTRAINT error_instances_code_shape_check CHECK (code IS NULL OR code ~ '^[A-Z]{3}-[0-9]{2}$'),
    CONSTRAINT error_instances_excluded_reason_check CHECK (
        excluded_reason IS NULL OR excluded_reason IN
            ('DISPUTED', 'AI_UNREVIEWED', 'POOR_AUDIO', 'REPORTED_WRONG', 'INTERRUPTED_BLANK')
    ),
    CONSTRAINT error_instances_removed_reason_check CHECK (
        removed_reason IS NULL OR removed_reason IN ('REGRADED_CORRECT')
    )
);

CREATE INDEX error_instances_user_time_idx ON error_instances (user_id, occurred_at DESC);
CREATE INDEX error_instances_user_pattern_idx ON error_instances (user_id, pattern_id);

-- The diagnosis of one wrong answer, or of a pair diagnosed once (F03-R11, F03-R19).
CREATE TABLE diagnoses (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    attempt_id uuid NOT NULL,
    question_ids uuid[] NOT NULL,           -- one question, or a pair
    op_id uuid NOT NULL,                    -- idempotency of the save call
    user_answer jsonb,                      -- never logged
    replays integer NOT NULL,
    speed numeric(3,2) NOT NULL,
    transcript_shown_after integer,
    keyword_checks jsonb NOT NULL DEFAULT '[]',
    system_cause text,
    final_cause text NOT NULL,
    blank_reason text,
    guessed boolean NOT NULL DEFAULT false,
    fix jsonb,
    duration_ms integer NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT diagnoses_user_op_key UNIQUE (user_id, op_id),
    CONSTRAINT diagnoses_question_ids_check CHECK (cardinality(question_ids) BETWEEN 1 AND 2),
    CONSTRAINT diagnoses_replays_check CHECK (replays BETWEEN 0 AND 50),
    CONSTRAINT diagnoses_speed_check CHECK (speed BETWEEN 0.50 AND 2.00),
    CONSTRAINT diagnoses_keyword_checks_check CHECK (
        jsonb_typeof(keyword_checks) = 'array' AND jsonb_array_length(keyword_checks) <= 3
    ),
    CONSTRAINT diagnoses_blank_reason_check CHECK (
        blank_reason IS NULL OR blank_reason IN ('NOT_IN_TIME', 'DID_NOT_KNOW')
    ),
    CONSTRAINT diagnoses_duration_check CHECK (duration_ms >= 0)
);

CREATE INDEX diagnoses_user_attempt_idx ON diagnoses (user_id, attempt_id);
