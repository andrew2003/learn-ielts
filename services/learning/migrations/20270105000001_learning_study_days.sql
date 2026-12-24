-- Study days (F12-R07, F13-R10, F15-R01): the seconds a learner studied on each calendar day of
-- the zone they had when the span was stored, the daily goal of that day, and the points given
-- for effort. Learner data: deleted by `user_id` with the account.

-- The zone in force when the span was stored; rows written before this column have none yet.
ALTER TABLE activity_intervals ADD COLUMN tz text;

CREATE INDEX activity_intervals_unzoned_idx ON activity_intervals (user_id) WHERE tz IS NULL;

CREATE TABLE study_days (
    user_id uuid NOT NULL,
    day date NOT NULL,
    seconds integer NOT NULL,
    first_at timestamptz NOT NULL,
    last_at timestamptz NOT NULL,
    goal_minutes smallint NOT NULL,
    goal_met_at timestamptz,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, day),
    CONSTRAINT study_days_seconds_check CHECK (seconds >= 0),
    CONSTRAINT study_days_goal_check CHECK (goal_minutes BETWEEN 5 AND 240),
    CONSTRAINT study_days_span_check CHECK (first_at <= last_at)
);

CREATE TABLE point_entries (
    user_id uuid NOT NULL,
    day date NOT NULL,
    code text NOT NULL,
    ref_key text NOT NULL,
    points smallint NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, day, code, ref_key),
    CONSTRAINT point_entries_code_check CHECK (code ~ '^[A-Z][A-Z_]*$'),
    CONSTRAINT point_entries_points_check CHECK (points > 0)
);
