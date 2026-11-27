-- Answers of an attempt. `attempt_ops` is every operation received, once per `op_id`, with what
-- became of it; `attempt_responses` is the winning answer per question; `attempt_annotations`
-- is the whole list of highlights, notes and marks with its version.

CREATE TABLE attempt_responses (
    attempt_id uuid NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
    question_id uuid NOT NULL,
    value jsonb NOT NULL,                   -- a string, a list of strings or JSON null (cleared)
    seq integer NOT NULL,
    op_id uuid NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT attempt_responses_pkey PRIMARY KEY (attempt_id, question_id),
    CONSTRAINT attempt_responses_seq_check CHECK (seq >= 1),
    CONSTRAINT attempt_responses_value_check CHECK (octet_length(value::text) <= 4096)
);

CREATE TABLE attempt_ops (
    attempt_id uuid NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
    op_id uuid NOT NULL,
    seq integer NOT NULL,
    question_id uuid NOT NULL,
    value jsonb NOT NULL,
    client_ts timestamptz NOT NULL,
    received_at timestamptz NOT NULL,
    outcome text NOT NULL,                  -- applied, rejected, or aside (arrived after submission)
    reject_reason text,
    CONSTRAINT attempt_ops_pkey PRIMARY KEY (attempt_id, op_id),
    CONSTRAINT attempt_ops_seq_check CHECK (seq >= 1),
    CONSTRAINT attempt_ops_value_check CHECK (octet_length(value::text) <= 4096),
    CONSTRAINT attempt_ops_outcome_check CHECK (outcome IN ('applied', 'rejected', 'aside')),
    CONSTRAINT attempt_ops_reason_check CHECK (
        (outcome = 'rejected') = (reject_reason IS NOT NULL)
    )
);

CREATE TABLE attempt_annotations (
    attempt_id uuid PRIMARY KEY REFERENCES attempts (id) ON DELETE CASCADE,
    version integer NOT NULL,
    items jsonb NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT attempt_annotations_version_check CHECK (version >= 1),
    CONSTRAINT attempt_annotations_size_check CHECK (octet_length(items::text) <= 1048576)
);
