-- The guided 20-minute listening sessions (F03-R01). A learner has one open at a time. Only the
-- words picked before listening are kept, never their meaning, a transcript or a key. Learner
-- data: deleted by `user_id` with the account.

CREATE TABLE guided_sessions (
    session_id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    test_id uuid NOT NULL,
    version_id uuid NOT NULL,
    section_id uuid NOT NULL,
    part smallint NOT NULL,
    step text NOT NULL,
    position_ms integer NOT NULL,
    attempt_id uuid,
    keywords text[] NOT NULL,
    reason jsonb NOT NULL,
    state text NOT NULL,
    result_correct integer,
    result_total integer,
    version integer NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    finished_at timestamptz,
    CONSTRAINT guided_sessions_part_check CHECK (part BETWEEN 1 AND 4),
    CONSTRAINT guided_sessions_step_check CHECK (
        step IN ('keywords', 'listen', 'diagnose', 'fix', 'wrap_up')
    ),
    CONSTRAINT guided_sessions_position_check CHECK (position_ms >= 0),
    CONSTRAINT guided_sessions_state_check CHECK (state IN ('open', 'finished')),
    CONSTRAINT guided_sessions_finished_check CHECK ((state = 'finished') = (finished_at IS NOT NULL))
);

CREATE UNIQUE INDEX guided_sessions_one_open_key ON guided_sessions (user_id)
    WHERE state = 'open';
CREATE INDEX guided_sessions_user_finished_idx ON guided_sessions (user_id, finished_at DESC);
