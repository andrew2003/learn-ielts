-- Grammar sessions: a lesson or a review of one topic, the exercises it asked, and the learner's
-- answers. The values a learner typed and the comments on them are learner data; nothing here is
-- deleted by a cascade except the links from a session to its exercises.

CREATE TABLE grammar_sessions (
    session_id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    topic_code text NOT NULL REFERENCES grammar_topics (code),
    mode text NOT NULL,
    lesson_version integer NOT NULL,
    step text NOT NULL,
    state text NOT NULL DEFAULT 'open',
    mastery_before text,
    summary jsonb,
    started_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    finished_at timestamptz,
    FOREIGN KEY (topic_code, lesson_version) REFERENCES grammar_lessons (topic_code, version),
    CONSTRAINT grammar_sessions_mode_check
        CHECK (mode IN ('lesson', 'review', 'game_fix_error', 'game_reorder')),
    CONSTRAINT grammar_sessions_step_check
        CHECK (step IN ('examples', 'rule', 'practice', 'use', 'wrap_up')),
    CONSTRAINT grammar_sessions_state_check CHECK (state IN ('open', 'finished')),
    CONSTRAINT grammar_sessions_finished_check
        CHECK ((state = 'finished') = (finished_at IS NOT NULL)
            AND (state = 'finished') = (summary IS NOT NULL)),
    CONSTRAINT grammar_sessions_summary_check
        CHECK (summary IS NULL OR jsonb_typeof(summary) = 'object')
);

CREATE UNIQUE INDEX grammar_sessions_one_open_idx
    ON grammar_sessions (user_id, topic_code, mode) WHERE state = 'open';

CREATE INDEX grammar_sessions_user_idx ON grammar_sessions (user_id, state, updated_at DESC);

CREATE TABLE grammar_session_exercises (
    session_id uuid NOT NULL REFERENCES grammar_sessions (session_id) ON DELETE CASCADE,
    position smallint NOT NULL,
    exercise_id uuid NOT NULL REFERENCES grammar_exercises (exercise_id),
    PRIMARY KEY (session_id, position),
    CONSTRAINT grammar_session_exercises_position_check CHECK (position BETWEEN 0 AND 19),
    CONSTRAINT grammar_session_exercises_once_key UNIQUE (session_id, exercise_id)
);

CREATE TABLE grammar_answers (
    answer_id uuid PRIMARY KEY,
    session_id uuid NOT NULL REFERENCES grammar_sessions (session_id),
    user_id uuid NOT NULL,
    exercise_id uuid NOT NULL REFERENCES grammar_exercises (exercise_id),
    op_id uuid NOT NULL,
    value jsonb NOT NULL,
    correct boolean,
    counted boolean NOT NULL,
    error_code text,
    feedback_state text,
    feedback jsonb,
    feedback_job_id uuid,
    feedback_lease_until timestamptz,
    disputed_at timestamptz,
    created_at timestamptz NOT NULL,
    CONSTRAINT grammar_answers_op_key UNIQUE (user_id, op_id),
    CONSTRAINT grammar_answers_value_check
        CHECK (jsonb_typeof(value) IN ('string', 'array') AND octet_length(value::text) <= 8192),
    CONSTRAINT grammar_answers_feedback_state_check
        CHECK (feedback_state IN ('pending', 'done', 'failed')),
    CONSTRAINT grammar_answers_feedback_kind_check
        CHECK ((correct IS NULL) = (feedback_state IS NOT NULL)),
    CONSTRAINT grammar_answers_counted_check CHECK (correct IS NOT NULL OR NOT counted),
    CONSTRAINT grammar_answers_error_code_check
        CHECK (error_code IS NULL OR error_code ~ '^[A-Z]{3}-[0-9]{2}$'),
    CONSTRAINT grammar_answers_feedback_check
        CHECK (feedback IS NULL OR jsonb_typeof(feedback) = 'object')
);

CREATE UNIQUE INDEX grammar_answers_first_idx
    ON grammar_answers (session_id, exercise_id) WHERE counted;

CREATE INDEX grammar_answers_session_idx ON grammar_answers (session_id, created_at);

CREATE INDEX grammar_answers_pending_idx
    ON grammar_answers (session_id, created_at DESC) WHERE feedback_state = 'pending';

CREATE INDEX grammar_answers_recent_idx
    ON grammar_answers (user_id, exercise_id, created_at DESC) WHERE counted;
