-- Vocabulary cards, the sentences they came from, their schedule, the review log and word lists.
-- Every row of a learner holds `user_id`, and a child row references its card with it, so a row
-- can never point at another learner's card.

CREATE TABLE cards (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    headword text NOT NULL,
    headword_key text NOT NULL,
    meaning_key text NOT NULL,
    sense_id uuid,
    pos text,
    ipa_uk text,
    ipa_us text,
    meaning_vi text,
    meaning_en text,
    word_family jsonb NOT NULL DEFAULT '[]',
    paraphrases jsonb NOT NULL DEFAULT '[]',
    collocations jsonb NOT NULL DEFAULT '[]',
    topic text,
    cefr text,
    note text,
    image_key text,
    state text NOT NULL DEFAULT 'active',
    needs_check boolean NOT NULL DEFAULT false,
    autofill text NOT NULL DEFAULT 'idle',
    cambridge_checked_at timestamptz,
    revision integer NOT NULL DEFAULT 1,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    deleted_at timestamptz,
    UNIQUE (id, user_id),
    CONSTRAINT cards_headword_check CHECK (char_length(headword) BETWEEN 1 AND 100),
    CONSTRAINT cards_meaning_vi_check CHECK (char_length(meaning_vi) <= 500),
    CONSTRAINT cards_meaning_en_check CHECK (char_length(meaning_en) <= 500),
    CONSTRAINT cards_note_check CHECK (char_length(note) <= 2000),
    CONSTRAINT cards_cefr_check CHECK (cefr IN ('A1', 'A2', 'B1', 'B2', 'C1', 'C2')),
    CONSTRAINT cards_state_check CHECK (state IN ('active', 'known', 'suspended')),
    CONSTRAINT cards_autofill_check CHECK (autofill IN ('idle', 'pending', 'failed'))
);

-- One card per meaning of a word; a deleted card does not block a new one.
CREATE UNIQUE INDEX cards_meaning_idx ON cards (user_id, headword_key, meaning_key)
    WHERE deleted_at IS NULL;
CREATE INDEX cards_list_idx ON cards (user_id, created_at DESC, id DESC);

-- Where each field of a card came from, and the version before the last change.
CREATE TABLE card_fields (
    card_id uuid NOT NULL,
    user_id uuid NOT NULL,
    field text NOT NULL,
    source text NOT NULL,
    revision integer NOT NULL DEFAULT 0,
    previous jsonb,
    PRIMARY KEY (card_id, field),
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE,
    CONSTRAINT card_fields_field_check CHECK (field IN (
        'pos', 'ipa_uk', 'ipa_us', 'meaning_vi', 'meaning_en', 'word_family', 'paraphrases',
        'collocations', 'topic', 'cefr', 'note'
    )),
    CONSTRAINT card_fields_source_check CHECK (source IN ('user', 'original', 'ai'))
);

-- A sentence is the learner's own material: never logged, never in an event.
CREATE TABLE card_contexts (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    card_id uuid NOT NULL,
    sentence text NOT NULL,
    sentence_hash bytea NOT NULL,
    source_kind text NOT NULL,
    section_id uuid,
    attempt_id uuid,
    start_ms integer,
    end_ms integer,
    created_at timestamptz NOT NULL,
    UNIQUE (card_id, sentence_hash),
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE,
    CONSTRAINT card_contexts_sentence_check CHECK (char_length(sentence) BETWEEN 1 AND 500),
    CONSTRAINT card_contexts_hash_check CHECK (octet_length(sentence_hash) = 32),
    CONSTRAINT card_contexts_source_check CHECK (
        source_kind IN ('manual', 'listening', 'reading', 'error', 'deck', 'import')
    ),
    CONSTRAINT card_contexts_time_check CHECK (start_ms >= 0 AND end_ms >= start_ms)
);

-- The schedule of one kind of memory of a card. It is rebuilt from `reviews`; all the schedule
-- columns are empty until the first review.
CREATE TABLE card_memories (
    card_id uuid NOT NULL,
    memory text NOT NULL,
    user_id uuid NOT NULL,
    enabled boolean NOT NULL,
    stability real,
    stability_fast real,
    difficulty real,
    due_at timestamptz,
    scheduled_due_at timestamptz,
    last_scheduled_day date,
    reps integer NOT NULL DEFAULT 0,
    lapses integer NOT NULL DEFAULT 0,
    params_version integer,
    PRIMARY KEY (card_id, memory),
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE,
    CONSTRAINT card_memories_memory_check CHECK (memory IN ('read', 'listen', 'use'))
);

CREATE INDEX card_memories_due_idx ON card_memories (user_id, due_at) WHERE enabled;

-- The log of reviews: rows are only added. An undo is a row of its own that names the review it
-- cancels. `local_date` is the study day at the time of the review.
CREATE TABLE reviews (
    user_id uuid NOT NULL,
    op_id uuid NOT NULL,
    card_id uuid NOT NULL,
    memory text NOT NULL,
    game text,
    rating text,
    elapsed_ms integer,
    reviewed_at timestamptz NOT NULL,
    local_date date NOT NULL,
    undo_op_id uuid,
    received_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, op_id),
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE,
    CONSTRAINT reviews_memory_check CHECK (memory IN ('read', 'listen', 'use')),
    CONSTRAINT reviews_game_check CHECK (game IN (
        'flashcard', 'catch_sound', 'type_by_ear', 'synonym_pairs', 'patch_sentence',
        'collocation_match'
    )),
    CONSTRAINT reviews_rating_check CHECK (rating IN ('again', 'hard', 'good', 'easy')),
    CONSTRAINT reviews_elapsed_check CHECK (elapsed_ms >= 0),
    CONSTRAINT reviews_kind_check CHECK (
        (undo_op_id IS NULL AND rating IS NOT NULL AND game IS NOT NULL)
        OR (undo_op_id IS NOT NULL AND rating IS NULL AND game IS NULL)
    )
);

CREATE INDEX reviews_replay_idx ON reviews (card_id, memory, reviewed_at, op_id);

-- A row is never changed. Deleting stays possible: erasing an account removes its log.
CREATE FUNCTION reviews_are_only_added() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'reviews are only added, never changed';
END;
$$;

CREATE TRIGGER reviews_no_update BEFORE UPDATE ON reviews
    FOR EACH ROW EXECUTE FUNCTION reviews_are_only_added();

-- Word lists: of the system (no user) or of a learner.
CREATE TABLE decks (
    id uuid PRIMARY KEY,
    user_id uuid,
    kind text NOT NULL,
    title text NOT NULL,
    visibility text NOT NULL DEFAULT 'private',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    deleted_at timestamptz,
    UNIQUE (id, user_id),
    CONSTRAINT decks_kind_check CHECK (kind IN ('system', 'user')),
    CONSTRAINT decks_owner_check CHECK ((kind = 'system') = (user_id IS NULL)),
    CONSTRAINT decks_title_check CHECK (char_length(title) BETWEEN 1 AND 100),
    CONSTRAINT decks_visibility_check CHECK (visibility IN ('private', 'contribute'))
);

CREATE INDEX decks_user_idx ON decks (user_id);

CREATE TABLE deck_items (
    id uuid PRIMARY KEY,
    deck_id uuid NOT NULL REFERENCES decks (id) ON DELETE CASCADE,
    user_id uuid,
    position integer NOT NULL,
    headword text NOT NULL,
    headword_key text NOT NULL,
    meaning_key text NOT NULL,
    pos text,
    meaning_vi text,
    meaning_en text,
    sense_id uuid,
    card_id uuid,
    UNIQUE (deck_id, headword_key, meaning_key),
    FOREIGN KEY (deck_id, user_id) REFERENCES decks (id, user_id) ON DELETE CASCADE,
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE SET NULL (card_id),
    CONSTRAINT deck_items_card_check CHECK (card_id IS NULL OR user_id IS NOT NULL)
);

CREATE INDEX deck_items_card_idx ON deck_items (card_id);
