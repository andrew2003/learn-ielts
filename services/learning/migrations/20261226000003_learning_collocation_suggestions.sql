-- Phrases suggested from the learner's lessons. A lesson is read once in the background; only
-- phrases that a reference list also has are kept. The list is reference data, the other two
-- tables are the learner's: their phrases and sentences are never logged, never in an event.

CREATE TABLE collocation_source_keys (
    source text NOT NULL,
    -- The words of an expression in order, or a headword and its partner.
    key text NOT NULL,
    licence text NOT NULL,
    words text[] NOT NULL,
    any_order boolean NOT NULL,
    PRIMARY KEY (source, key)
);

CREATE INDEX collocation_source_keys_words_idx ON collocation_source_keys USING gin (words);

CREATE TABLE collocation_scans (
    user_id uuid NOT NULL,
    section_id uuid NOT NULL,
    state text NOT NULL DEFAULT 'pending',
    job_id uuid,
    tries integer NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL,
    claimed_until timestamptz,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, section_id),
    CONSTRAINT collocation_scans_state_check CHECK (state IN ('pending', 'done'))
);

CREATE INDEX collocation_scans_next_idx ON collocation_scans (next_at) WHERE state = 'pending';

CREATE TABLE collocation_suggestions (
    user_id uuid NOT NULL,
    section_id uuid NOT NULL,
    phrase_key text NOT NULL,
    sentence_id uuid NOT NULL,
    phrase text NOT NULL,
    pattern text NOT NULL,
    meaning_vi text NOT NULL,
    l1_match text NOT NULL,
    evidence text NOT NULL,
    flags text[] NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, phrase_key)
);
