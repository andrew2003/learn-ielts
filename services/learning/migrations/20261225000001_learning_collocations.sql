-- Collocations are cards of their own kind, so their memories, schedule, review log and sync are
-- those of the cards. What only a phrase has lives beside the card. Phrases, sentences and typed
-- answers are the learner's own: never logged, never in an event.

ALTER TABLE cards ADD COLUMN kind text NOT NULL DEFAULT 'word'
    CONSTRAINT cards_kind_check CHECK (kind IN ('word', 'collocation'));

CREATE TABLE collocations (
    card_id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    pattern text NOT NULL,
    l1_match text NOT NULL DEFAULT 'unknown',
    register text,
    wrong_pairing text,
    variants jsonb NOT NULL DEFAULT '[]',
    -- The verb of the phrase, so that one session does not hold two phrases with it.
    verb_key text,
    step text NOT NULL DEFAULT 'notice',
    source text NOT NULL,
    -- The study day the phrase was first put in a session.
    started_day date,
    -- The revision of each edited field.
    revisions jsonb NOT NULL DEFAULT '{}',
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE,
    CONSTRAINT collocations_pattern_check CHECK (pattern IN (
        'verb_noun', 'adj_noun', 'noun_noun', 'adv_adj', 'verb_prep', 'adj_or_noun_prep'
    )),
    CONSTRAINT collocations_l1_check CHECK (l1_match IN ('same', 'different', 'unknown')),
    CONSTRAINT collocations_register_check
        CHECK (register IN ('formal', 'neutral', 'informal')),
    CONSTRAINT collocations_wrong_check CHECK (char_length(wrong_pairing) <= 100),
    CONSTRAINT collocations_step_check
        CHECK (step IN ('notice', 'contrast', 'recall', 'produce', 'done')),
    CONSTRAINT collocations_source_check
        CHECK (source IN ('manual', 'lesson', 'error', 'system'))
);

CREATE INDEX collocations_user_idx ON collocations (user_id);

CREATE TABLE collocation_sessions (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    study_day date NOT NULL,
    created_at timestamptz NOT NULL,
    finished_at timestamptz,
    UNIQUE (id, user_id)
);

-- One open session per learner.
CREATE UNIQUE INDEX collocation_sessions_open_idx ON collocation_sessions (user_id)
    WHERE finished_at IS NULL;

CREATE TABLE collocation_session_items (
    session_id uuid NOT NULL,
    card_id uuid NOT NULL,
    user_id uuid NOT NULL,
    position integer NOT NULL,
    done boolean NOT NULL DEFAULT false,
    -- A phrase met again after its steps, not one being learned.
    revisit boolean NOT NULL,
    PRIMARY KEY (session_id, card_id),
    FOREIGN KEY (session_id, user_id)
        REFERENCES collocation_sessions (id, user_id) ON DELETE CASCADE,
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE
);

CREATE INDEX collocation_session_items_card_idx ON collocation_session_items (card_id);

CREATE TABLE collocation_answers (
    user_id uuid NOT NULL,
    op_id uuid NOT NULL,
    session_id uuid NOT NULL,
    card_id uuid NOT NULL,
    step text NOT NULL,
    value text NOT NULL,
    correct boolean NOT NULL,
    -- What was answered, given again when the same op comes back.
    result jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, op_id),
    FOREIGN KEY (session_id, user_id)
        REFERENCES collocation_sessions (id, user_id) ON DELETE CASCADE,
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE,
    CONSTRAINT collocation_answers_step_check
        CHECK (step IN ('notice', 'contrast', 'recall', 'produce', 'revisit')),
    CONSTRAINT collocation_answers_value_check CHECK (char_length(value) <= 500)
);

CREATE INDEX collocation_answers_card_idx ON collocation_answers (card_id);
CREATE INDEX collocation_answers_session_idx ON collocation_answers (session_id);
