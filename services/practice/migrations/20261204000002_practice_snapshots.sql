-- The exam-safe copy of a section at the moment an attempt was made. Written once, never updated:
-- a later edit of the test does not change an attempt that already started. It holds no answer,
-- accepted set, evidence, transcript or key.

CREATE TABLE attempt_snapshots (
    attempt_id uuid PRIMARY KEY REFERENCES attempts (id) ON DELETE CASCADE,
    content jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT attempt_snapshots_size_check CHECK (octet_length(content::text) <= 1048576)
);
