-- The study session of one learner for one local day, and its items. `version` goes up with every
-- change and is the ETag. An item that was removed or deferred stays as a row in the state
-- `removed`, so that a rebuild does not bring it back. Learner data.

CREATE TABLE daily_sessions (
    session_id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    study_date date NOT NULL,
    tz text NOT NULL,
    minutes_planned integer NOT NULL,
    light boolean NOT NULL,
    version integer NOT NULL DEFAULT 1,
    state text NOT NULL DEFAULT 'planned',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT daily_sessions_day_key UNIQUE (user_id, study_date),
    CONSTRAINT daily_sessions_state_check CHECK (state IN ('planned', 'in_progress', 'done')),
    CONSTRAINT daily_sessions_minutes_check CHECK (minutes_planned >= 0),
    CONSTRAINT daily_sessions_version_check CHECK (version >= 1)
);

CREATE TABLE daily_session_items (
    item_id uuid PRIMARY KEY,
    session_id uuid NOT NULL REFERENCES daily_sessions (session_id) ON DELETE CASCADE,
    user_id uuid NOT NULL,
    ord integer NOT NULL,
    kind text NOT NULL,
    topic_code text,
    section_id uuid,
    pattern_id uuid,
    error_code text,
    minutes integer NOT NULL,
    reason jsonb NOT NULL,
    state text NOT NULL DEFAULT 'pending',
    position jsonb,
    origin text NOT NULL,
    deferred_to date,
    updated_at timestamptz NOT NULL,
    CONSTRAINT daily_session_items_kind_check CHECK (kind IN
        ('vocab_review', 'grammar_lesson', 'grammar_review', 'error_fix', 'listening_guided',
         'listening_exercise')),
    CONSTRAINT daily_session_items_state_check CHECK (state IN
        ('pending', 'in_progress', 'paused', 'done', 'removed')),
    CONSTRAINT daily_session_items_origin_check CHECK (origin IN ('rules', 'user')),
    CONSTRAINT daily_session_items_minutes_check CHECK (minutes BETWEEN 0 AND 240),
    CONSTRAINT daily_session_items_reason_check CHECK (jsonb_typeof(reason) = 'object'),
    CONSTRAINT daily_session_items_position_check CHECK (
        position IS NULL OR jsonb_typeof(position) = 'object'
    ),
    CONSTRAINT daily_session_items_error_code_check CHECK (
        error_code IS NULL OR error_code ~ '^[A-Z]{3}-[0-9]{2}$'
    )
);

CREATE INDEX daily_session_items_session_idx ON daily_session_items (session_id, ord);
CREATE INDEX daily_session_items_user_idx ON daily_session_items (user_id, updated_at DESC);
CREATE INDEX daily_session_items_deferred_idx
    ON daily_session_items (user_id, deferred_to) WHERE deferred_to IS NOT NULL;
