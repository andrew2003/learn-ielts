-- Listening lessons written by AI (F03-R04): one row per compose job, so a lesson is stored once.
-- The lesson is an ordinary test of the learner; this table only says that it is an AI lesson
-- and at which level it was made.

CREATE TABLE ai_lessons (
    job_id uuid PRIMARY KEY,
    owner_id uuid NOT NULL,
    test_id uuid NOT NULL REFERENCES tests (id) ON DELETE CASCADE,
    section_id uuid NOT NULL,
    version_id uuid NOT NULL,
    level smallint NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT ai_lessons_test_key UNIQUE (test_id),
    CONSTRAINT ai_lessons_level_check CHECK (level BETWEEN 1 AND 4)
);

CREATE INDEX ai_lessons_owner_level_idx ON ai_lessons (owner_id, level);

-- A test made by AI is never trusted as official.
ALTER TABLE tests ADD CONSTRAINT tests_ai_made_unverified_check
    CHECK (source_kind <> 'ai_made' OR trust = 'unverified');
