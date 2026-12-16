-- What the code that turns grading events into error rows needs: retry bookkeeping on the inbox,
-- the number of questions of a type on each error row, one more excluded reason, and the right
-- answers (for the error rate and for "right again" in the error patterns). No answer text is
-- kept in `correct_answers`.

ALTER TABLE graded_events
    ADD COLUMN apply_failures integer NOT NULL DEFAULT 0,
    ADD COLUMN apply_retry_at timestamptz,
    ADD COLUMN skipped_reason text,
    ADD CONSTRAINT graded_events_skipped_reason_check CHECK (
        skipped_reason IS NULL OR skipped_reason IN ('NOT_LISTENING', 'NOT_FOUND', 'SUPERSEDED')
    ),
    ADD CONSTRAINT graded_events_apply_failures_check CHECK (apply_failures >= 0);

CREATE INDEX graded_events_attempt_version_idx ON graded_events (attempt_id, grade_version);

ALTER TABLE error_instances
    ADD COLUMN type_question_count smallint;

ALTER TABLE error_instances DROP CONSTRAINT error_instances_excluded_reason_check;
ALTER TABLE error_instances ADD CONSTRAINT error_instances_excluded_reason_check CHECK (
    excluded_reason IS NULL OR excluded_reason IN
        ('DISPUTED', 'AI_UNREVIEWED', 'POOR_AUDIO', 'REPORTED_WRONG', 'INTERRUPTED_BLANK', 'GUESSED')
);

CREATE INDEX error_instances_attempt_idx ON error_instances (user_id, attempt_id);

CREATE TABLE correct_answers (
    attempt_id uuid NOT NULL,
    question_id uuid NOT NULL,
    user_id uuid NOT NULL,
    skill text NOT NULL,
    mode text NOT NULL,
    code text NOT NULL,                     -- question type slug in upper case, or OTHER
    question_type text NOT NULL,            -- lower-case slug, or other
    occurred_at timestamptz NOT NULL,
    PRIMARY KEY (attempt_id, question_id),
    CONSTRAINT correct_answers_skill_check CHECK (skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT correct_answers_mode_check CHECK (mode IN ('exam', 'practice'))
);

CREATE INDEX correct_answers_user_mode_idx ON correct_answers (user_id, skill, mode, occurred_at);
CREATE INDEX correct_answers_user_code_idx ON correct_answers (user_id, skill, code, occurred_at);
