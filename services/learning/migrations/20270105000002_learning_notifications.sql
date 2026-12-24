-- Study reminders and notices (F15-R01, R03, R05, R12). A row is planned, then delivered
-- (announced by event) or cancelled. Learner data: deleted by `user_id` with the account.

CREATE TABLE notifications (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    group_name text NOT NULL,
    kind text NOT NULL,
    params jsonb NOT NULL,
    screen text NOT NULL,
    target_id uuid,
    dedupe_key text NOT NULL,
    deliver_at timestamptz NOT NULL,
    delivered_at timestamptz,
    cancelled_at timestamptz,
    read_at timestamptz,
    created_at timestamptz NOT NULL,
    CONSTRAINT notifications_dedupe_key UNIQUE (user_id, dedupe_key),
    CONSTRAINT notifications_group_check CHECK (group_name IN ('study', 'result', 'content', 'account')),
    CONSTRAINT notifications_kind_check CHECK (kind ~ '^[A-Z][A-Z_]*$'),
    CONSTRAINT notifications_end_check CHECK (delivered_at IS NULL OR cancelled_at IS NULL)
);

CREATE INDEX notifications_due_idx ON notifications (deliver_at)
    WHERE delivered_at IS NULL AND cancelled_at IS NULL;
CREATE INDEX notifications_inbox_idx ON notifications (user_id, delivered_at DESC);

-- No row means the defaults: every group on every channel, quiet from 22:00 to 07:00.
CREATE TABLE notification_settings (
    user_id uuid PRIMARY KEY,
    groups jsonb,
    quiet_start time NOT NULL DEFAULT '22:00',
    quiet_end time NOT NULL DEFAULT '07:00',
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE notify_schedule (
    user_id uuid PRIMARY KEY,
    next_check_at timestamptz NOT NULL,
    first_seen_at timestamptz NOT NULL
);

CREATE INDEX notify_schedule_due_idx ON notify_schedule (next_check_at);

-- The local time of the daily reminder, from the settings; every copy is asked for again.
ALTER TABLE learner_profiles ADD COLUMN reminder_time time;

UPDATE learner_profiles SET stale = true;
