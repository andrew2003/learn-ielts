-- What the progress screens read (F12).

-- One row per graded attempt, filled from what `practice` says of the grade. Scores and counts
-- only: no answer, key or text of the learner.
CREATE TABLE progress_attempts (
    user_id uuid NOT NULL,
    attempt_id uuid NOT NULL,
    section_id uuid NOT NULL,
    skill text NOT NULL,
    mode text NOT NULL,
    submitted_at timestamptz NOT NULL,
    grade_version integer NOT NULL,
    raw integer NOT NULL,
    max integer NOT NULL,
    band numeric(2,1),
    band_note text,                         -- why there is no band, such as BELOW_4
    band_table_version integer,
    flags text[] NOT NULL DEFAULT '{}',
    source_kind text,
    trust text,
    by_type jsonb NOT NULL,                 -- [{type, answered, correct}]
    by_topic jsonb NOT NULL,                -- [{topic, answered, correct}]
    PRIMARY KEY (user_id, attempt_id),
    CONSTRAINT progress_attempts_skill_check
        CHECK (skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT progress_attempts_mode_check CHECK (mode IN ('exam', 'practice')),
    CONSTRAINT progress_attempts_grade_version_check CHECK (grade_version >= 1),
    CONSTRAINT progress_attempts_score_check CHECK (raw >= 0 AND max >= 0)
);

CREATE INDEX progress_attempts_user_skill_time_idx
    ON progress_attempts (user_id, skill, submitted_at);

-- The grading inbox is read a second time, for the rows above. Events received before this
-- migration are filled too.
ALTER TABLE graded_events
    ADD COLUMN progress_at timestamptz,
    ADD COLUMN progress_retry_at timestamptz,
    ADD COLUMN progress_failures integer NOT NULL DEFAULT 0;

CREATE INDEX graded_events_progress_idx ON graded_events (received_at) WHERE progress_at IS NULL;

-- When a new model or prompt started to grade, to mark it on the charts. No data of a learner.
CREATE TABLE model_changes (
    event_id uuid PRIMARY KEY,
    task text NOT NULL,
    version integer NOT NULL,
    occurred_at timestamptz NOT NULL
);

CREATE INDEX model_changes_time_idx ON model_changes (occurred_at);
