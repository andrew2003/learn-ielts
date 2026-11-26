-- Tables every service schema gets: events waiting to be sent, events already handled,
-- and events that kept failing.
CREATE TABLE outbox_events (
    event_id uuid PRIMARY KEY,
    subject text NOT NULL,
    payload jsonb NOT NULL,
    user_id uuid,
    trace_id text NOT NULL,
    schema_version integer NOT NULL,
    occurred_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    published_at timestamptz,
    attempts integer NOT NULL DEFAULT 0,
    next_attempt_at timestamptz NOT NULL,
    last_error text
);

CREATE INDEX outbox_events_due ON outbox_events (next_attempt_at) WHERE published_at IS NULL;

CREATE TABLE processed_events (
    consumer text NOT NULL,
    event_id uuid NOT NULL,
    processed_at timestamptz NOT NULL,
    PRIMARY KEY (consumer, event_id)
);

CREATE TABLE dead_letters (
    id uuid PRIMARY KEY,
    consumer text NOT NULL,
    event_id uuid,
    subject text NOT NULL,
    headers jsonb NOT NULL,
    payload jsonb,
    error text NOT NULL,
    delivery_count integer NOT NULL,
    created_at timestamptz NOT NULL,
    resolved_at timestamptz
);

CREATE INDEX dead_letters_open ON dead_letters (created_at) WHERE resolved_at IS NULL;
