-- Idempotency keys of the writes of this service: a write sent again with the same key is
-- answered from the stored result. The scope is the learner, so keys of two learners never meet.

CREATE TABLE idempotency_keys (
    scope uuid NOT NULL,
    method text NOT NULL,
    path text NOT NULL,
    key uuid NOT NULL,
    request_hash bytea NOT NULL,
    state text NOT NULL,
    status integer,
    body jsonb,
    created_at timestamptz NOT NULL,
    CONSTRAINT idempotency_keys_pkey PRIMARY KEY (scope, method, path, key),
    CONSTRAINT idempotency_keys_state_check CHECK (state IN ('in_progress', 'done'))
);

CREATE INDEX idempotency_keys_created_idx ON idempotency_keys (created_at);

