-- How a card was made, the cards waiting to be filled in the background, and previewed word lists.

ALTER TABLE cards ADD COLUMN origin text NOT NULL DEFAULT 'manual'
    CONSTRAINT cards_origin_check
    CHECK (origin IN ('manual', 'listening', 'reading', 'error', 'deck', 'import'));

-- One row per card that waits for its empty fields. `job_id` is empty until the job is made,
-- `claimed_until` is set while a sweep is making it.
CREATE TABLE card_autofill (
    card_id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    request_id uuid NOT NULL,
    job_id uuid,
    attempts integer NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL,
    claimed_until timestamptz,
    created_at timestamptz NOT NULL,
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE
);

CREATE INDEX card_autofill_next_idx ON card_autofill (next_at);
CREATE INDEX card_autofill_user_idx ON card_autofill (user_id);

-- A word list the learner looked at before saving it. `rows` holds the learner's own text:
-- never logged, never in an event.
CREATE TABLE card_imports (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    rows jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    committed_at timestamptz
);

CREATE INDEX card_imports_user_idx ON card_imports (user_id, expires_at);
