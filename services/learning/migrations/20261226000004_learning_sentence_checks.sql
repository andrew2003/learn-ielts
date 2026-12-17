-- The check of a sentence the learner wrote with a phrase. It is made in the background and
-- changes no step and no schedule. Sentences and comments are never logged, never in an event.

CREATE TABLE collocation_sentence_checks (
    user_id uuid NOT NULL,
    card_id uuid NOT NULL,
    -- The answer that brought the sentence.
    op_id uuid NOT NULL,
    sentence text NOT NULL,
    state text NOT NULL DEFAULT 'pending',
    job_id uuid,
    verdict text,
    comment_vi text,
    comment_en text,
    suggestion text,
    study_day date NOT NULL,
    tries integer NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL,
    claimed_until timestamptz,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, op_id),
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE,
    CONSTRAINT collocation_sentence_checks_state_check
        CHECK (state IN ('pending', 'ready', 'failed')),
    CONSTRAINT collocation_sentence_checks_verdict_check
        CHECK (verdict IN ('correct', 'needs_work', 'unsure'))
);

CREATE INDEX collocation_sentence_checks_card_idx
    ON collocation_sentence_checks (user_id, card_id, created_at);
CREATE INDEX collocation_sentence_checks_day_idx
    ON collocation_sentence_checks (user_id, study_day);
CREATE INDEX collocation_sentence_checks_next_idx
    ON collocation_sentence_checks (next_at) WHERE state = 'pending';
