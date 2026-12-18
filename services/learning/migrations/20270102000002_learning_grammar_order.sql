-- The order in which a learner sees the grammar topics. `topic_codes` holds the list only for
-- the mode `custom`; the other modes are computed when the map is read.

CREATE TABLE grammar_topic_order (
    user_id uuid PRIMARY KEY,
    mode text NOT NULL,
    topic_codes text[] NOT NULL DEFAULT '{}',
    updated_at timestamptz NOT NULL,
    CONSTRAINT grammar_topic_order_mode_check CHECK (mode IN ('map', 'errors_first', 'custom')),
    CONSTRAINT grammar_topic_order_codes_check CHECK (cardinality(topic_codes) <= 200)
);
