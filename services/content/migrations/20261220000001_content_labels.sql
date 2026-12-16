-- Labels of a test (F01-R10, F01-R23) and the classification jobs that fill them.
-- A label is stored once per source: `user` rows are set by the owner and no job ever writes
-- them, `ai` rows come from the classifier. The label that is shown is the `user` row when it
-- exists, else the `ai` row. Labels are data of the owner and are deleted with the test.

CREATE TABLE test_labels (
    test_id uuid NOT NULL REFERENCES tests (id) ON DELETE CASCADE,
    field text NOT NULL,
    skill text NOT NULL DEFAULT '',
    part smallint NOT NULL DEFAULT 0,
    first_question smallint NOT NULL DEFAULT 0,
    source text NOT NULL,
    value text NOT NULL,
    confidence real,
    taxonomy_version integer NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT test_labels_pkey PRIMARY KEY (test_id, field, skill, part, first_question, source),
    CONSTRAINT test_labels_field_check CHECK (field IN ('topic', 'context', 'accent', 'question_type')),
    CONSTRAINT test_labels_source_check CHECK (source IN ('user', 'ai')),
    CONSTRAINT test_labels_value_check CHECK (char_length(value) BETWEEN 1 AND 64),
    CONSTRAINT test_labels_confidence_check CHECK (confidence IS NULL OR (confidence >= 0 AND confidence <= 1)),
    CONSTRAINT test_labels_user_confidence_check CHECK (source <> 'user' OR confidence IS NULL),
    CONSTRAINT test_labels_part_check CHECK (part BETWEEN 0 AND 4),
    CONSTRAINT test_labels_first_question_check CHECK (first_question BETWEEN 0 AND 40)
);

CREATE INDEX test_labels_field_value_idx ON test_labels (field, value);

-- One classification per complete Listening version, asked after the test is finished.
CREATE TABLE classify_jobs (
    id uuid PRIMARY KEY,
    test_id uuid NOT NULL REFERENCES tests (id) ON DELETE CASCADE,
    version_id uuid NOT NULL,
    owner_id uuid NOT NULL,
    job_id uuid,
    state text NOT NULL DEFAULT 'new',
    code text,
    needs_check text[] NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL,
    asked_at timestamptz,
    finished_at timestamptz,
    applied_at timestamptz,
    CONSTRAINT classify_jobs_version_key UNIQUE (version_id),
    CONSTRAINT classify_jobs_job_key UNIQUE (job_id),
    CONSTRAINT classify_jobs_state_check CHECK (state IN ('new', 'waiting', 'done', 'failed')),
    CONSTRAINT classify_jobs_code_check CHECK (code IS NULL OR char_length(code) <= 60)
);

CREATE INDEX classify_jobs_test_idx ON classify_jobs (test_id);
CREATE INDEX classify_jobs_open_idx ON classify_jobs (created_at) WHERE applied_at IS NULL;
