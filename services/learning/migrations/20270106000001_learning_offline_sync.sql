-- Offline study: what a device sends back, what changed since it last looked, and the schedule
-- parameters fitted to one learner.

-- The time a device reported, kept only when it was corrected.
ALTER TABLE reviews ADD COLUMN device_at timestamptz;

-- The change feed of cards. `sync_heads` holds the last number given to a learner; a card keeps
-- the number of its latest change.
CREATE TABLE sync_heads (
    user_id uuid PRIMARY KEY,
    seq bigint NOT NULL
);

CREATE TABLE card_changes (
    user_id uuid NOT NULL,
    card_id uuid NOT NULL,
    seq bigint NOT NULL,
    PRIMARY KEY (user_id, card_id)
);

CREATE INDEX card_changes_seq_idx ON card_changes (user_id, seq);

-- Runs at commit. The learner's head stays locked until then, so numbers appear in the order of
-- the commits and a reader never steps over a change that commits late. `TG_ARGV[0]` names the
-- column of the row that holds the card.
CREATE FUNCTION log_card_change() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    changed uuid;
    next_seq bigint;
BEGIN
    changed := (to_jsonb(NEW) ->> TG_ARGV[0])::uuid;
    -- One number for each card a transaction touches.
    IF EXISTS (SELECT 1 FROM card_changes WHERE user_id = NEW.user_id AND card_id = changed
        AND xmin = pg_current_xact_id()::xid) THEN
        RETURN NULL;
    END IF;
    INSERT INTO sync_heads (user_id, seq) VALUES (NEW.user_id, 1)
        ON CONFLICT (user_id) DO UPDATE SET seq = sync_heads.seq + 1
        RETURNING seq INTO next_seq;
    INSERT INTO card_changes (user_id, card_id, seq) VALUES (NEW.user_id, changed, next_seq)
        ON CONFLICT (user_id, card_id) DO UPDATE SET seq = EXCLUDED.seq;
    RETURN NULL;
END;
$$;

CREATE CONSTRAINT TRIGGER cards_change_log AFTER INSERT OR UPDATE ON cards
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION log_card_change('id');
CREATE CONSTRAINT TRIGGER card_contexts_change_log AFTER INSERT OR UPDATE ON card_contexts
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION log_card_change('card_id');
CREATE CONSTRAINT TRIGGER card_fields_change_log AFTER INSERT OR UPDATE ON card_fields
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION log_card_change('card_id');
CREATE CONSTRAINT TRIGGER card_memories_change_log AFTER INSERT OR UPDATE ON card_memories
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION log_card_change('card_id');
CREATE CONSTRAINT TRIGGER collocations_change_log AFTER INSERT OR UPDATE ON collocations
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION log_card_change('card_id');
-- A sound that arrives shows in the card; the rest of this table is the queue that makes it.
CREATE CONSTRAINT TRIGGER card_audio_change_log AFTER UPDATE OF audio_id ON card_audio
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
    WHEN (NEW.audio_id IS DISTINCT FROM OLD.audio_id)
    EXECUTE FUNCTION log_card_change('card_id');

-- Cards from before the log.
INSERT INTO card_changes (user_id, card_id, seq)
SELECT user_id, id, row_number() OVER (PARTITION BY user_id ORDER BY updated_at, id) FROM cards;
INSERT INTO sync_heads (user_id, seq)
SELECT user_id, max(seq) FROM card_changes GROUP BY user_id;

-- The offline ops that were applied, with what they answered besides that.
CREATE TABLE sync_ops (
    user_id uuid NOT NULL,
    op_id uuid NOT NULL,
    outcome jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, op_id),
    CONSTRAINT sync_ops_outcome_check CHECK (jsonb_typeof(outcome) = 'object')
);

-- A card made offline whose meaning already had a card: the device's id and that card.
CREATE TABLE sync_aliases (
    user_id uuid NOT NULL,
    alias_id uuid NOT NULL,
    card_id uuid NOT NULL,
    PRIMARY KEY (user_id, alias_id),
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE
);

CREATE INDEX sync_aliases_card_idx ON sync_aliases (card_id);

-- Grammar answered offline: one finished review per learner, topic and study day.
ALTER TABLE grammar_sessions ADD COLUMN offline_day date;

CREATE UNIQUE INDEX grammar_sessions_offline_idx
    ON grammar_sessions (user_id, topic_code, offline_day) WHERE offline_day IS NOT NULL;

-- Schedule parameters fitted to a learner. Version 1 is the built-in set and is not stored.
CREATE TABLE fsrs_params (
    user_id uuid NOT NULL,
    version integer NOT NULL,
    parameters real[] NOT NULL,
    reviews_used integer NOT NULL,
    created_at timestamptz NOT NULL,
    retired_at timestamptz,
    PRIMARY KEY (user_id, version),
    CONSTRAINT fsrs_params_version_check CHECK (version >= 2),
    CONSTRAINT fsrs_params_parameters_check CHECK (cardinality(parameters) = 21),
    CONSTRAINT fsrs_params_reviews_check CHECK (reviews_used >= 0)
);
