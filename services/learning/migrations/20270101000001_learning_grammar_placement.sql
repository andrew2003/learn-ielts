-- The grammar level check: one row per learner. The question set is stored on the first read so
-- that the answers are graded against what was shown. Only counts are kept, never the answers.

CREATE TABLE grammar_placements (
    user_id uuid PRIMARY KEY,
    state text NOT NULL,
    level smallint,
    question_ids uuid[] NOT NULL,
    asked smallint NOT NULL DEFAULT 0,
    correct smallint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT grammar_placements_state_check CHECK (state IN ('not_done', 'done', 'skipped')),
    CONSTRAINT grammar_placements_level_check CHECK (level BETWEEN 1 AND 4),
    CONSTRAINT grammar_placements_state_level_check
        CHECK ((state = 'done') = (level IS NOT NULL)),
    CONSTRAINT grammar_placements_questions_check CHECK (cardinality(question_ids) <= 20),
    CONSTRAINT grammar_placements_counts_check
        CHECK (asked >= 0 AND correct >= 0 AND correct <= asked)
);
