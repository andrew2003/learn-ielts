-- A learner's report that a grammar exercise is wrong. One row per learner and exercise; the
-- open rows are the queue of the exercise review.

CREATE TABLE grammar_exercise_reports (
    report_id uuid PRIMARY KEY,
    exercise_id uuid NOT NULL REFERENCES grammar_exercises (exercise_id),
    user_id uuid NOT NULL,
    reason text NOT NULL,
    note text,
    state text NOT NULL DEFAULT 'open',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT grammar_exercise_reports_reason_check
        CHECK (reason IN ('two_correct_answers', 'wrong_answer', 'typo', 'unclear', 'other')),
    CONSTRAINT grammar_exercise_reports_note_check CHECK (char_length(note) <= 500),
    CONSTRAINT grammar_exercise_reports_state_check CHECK (state IN ('open', 'resolved')),
    CONSTRAINT grammar_exercise_reports_once_key UNIQUE (user_id, exercise_id)
);

CREATE INDEX grammar_exercise_reports_queue_idx
    ON grammar_exercise_reports (state, created_at);

CREATE INDEX grammar_exercise_reports_exercise_idx
    ON grammar_exercise_reports (exercise_id);
