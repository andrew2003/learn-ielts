-- Practice mode: a new open state, the choices of a practice attempt, and the questions the
-- server already told correct or wrong for. Nothing is dropped: the state constraint is replaced
-- by the same list plus `practicing`, and old code never writes the new state.

ALTER TABLE attempts DROP CONSTRAINT attempts_state_check;
ALTER TABLE attempts ADD CONSTRAINT attempts_state_check CHECK (
    state IN ('created', 'sound_check', 'listening', 'review_2min', 'submitted', 'graded',
              'interrupted', 'expired', 'practicing')
);

ALTER TABLE attempts
    ADD COLUMN selection jsonb,             -- null: the whole section; else the chosen groups or the wrong questions of a retake
    ADD COLUMN practice_options jsonb,      -- {reveal, timer_ms?}; null for an exam
    ADD COLUMN retake_of uuid;              -- the attempt this one was made from

-- A question that is revealed is frozen: later answers for it are rejected.
CREATE TABLE attempt_reveals (
    attempt_id uuid NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
    question_id uuid NOT NULL,
    answered boolean NOT NULL,
    correct boolean,
    revealed_at timestamptz NOT NULL,
    CONSTRAINT attempt_reveal_pk PRIMARY KEY (attempt_id, question_id),
    CONSTRAINT attempt_reveal_correct_check CHECK ((correct IS NULL) = (NOT answered))
);
