-- The shared pool of grammar exercises that passed every check, and the window in which jobs of
-- priority `night` may run. The pool holds no learner data: the content of an exercise and the
-- topic it belongs to. A row of `ai_night_window` is the one setting; no row means 01:00-05:00 in
-- Asia/Ho_Chi_Minh, enabled.

CREATE TABLE grammar_exercise_pool (
    hash text PRIMARY KEY,
    topic_code text NOT NULL,
    level smallint NOT NULL,
    error_code text NOT NULL,
    kind text NOT NULL,
    content jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT grammar_pool_hash_check CHECK (hash ~ '^[0-9a-f]{64}$'),
    CONSTRAINT grammar_pool_topic_check CHECK (topic_code ~ '^GR-[1-4]-[0-9]{2}$'),
    CONSTRAINT grammar_pool_level_check CHECK (level BETWEEN 1 AND 4),
    CONSTRAINT grammar_pool_code_check CHECK (error_code ~ '^[A-Z]{3}-[0-9]{2}$'),
    CONSTRAINT grammar_pool_content_check CHECK (octet_length(content::text) <= 16384)
);

CREATE INDEX grammar_exercise_pool_pick
    ON grammar_exercise_pool (topic_code, error_code, kind, created_at, hash);

CREATE TABLE ai_night_window (
    id smallint PRIMARY KEY,
    enabled boolean NOT NULL DEFAULT true,
    start_minute smallint NOT NULL,
    end_minute smallint NOT NULL,
    tz text NOT NULL,
    updated_at timestamptz NOT NULL,
    updated_by text NOT NULL,
    CONSTRAINT ai_night_window_one_row CHECK (id = 1),
    CONSTRAINT ai_night_window_start_check CHECK (start_minute BETWEEN 0 AND 1439),
    CONSTRAINT ai_night_window_end_check CHECK (end_minute BETWEEN 0 AND 1439),
    CONSTRAINT ai_night_window_actor_check CHECK (char_length(updated_by) BETWEEN 1 AND 60)
);
