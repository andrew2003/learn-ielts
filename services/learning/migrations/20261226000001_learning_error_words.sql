-- Wrong answers that may become word cards. The key is what makes one error one card: a row
-- stays after its card is made, so a repeated event or a deleted card never makes another.

CREATE TABLE error_words (
    user_id uuid NOT NULL,
    error_id uuid NOT NULL,
    state text NOT NULL DEFAULT 'pending'
        CONSTRAINT error_words_state_check CHECK (state IN ('pending', 'done', 'skipped')),
    card_id uuid,
    tries integer NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL,
    claimed_until timestamptz,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, error_id)
);

CREATE INDEX error_words_due_idx ON error_words (next_at) WHERE state = 'pending';
