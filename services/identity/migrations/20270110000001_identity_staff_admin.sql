-- Two-step sign-in for staff, the account type a sign-in code is for, account locking and
-- entitlement groups.

CREATE TABLE staff_totp (
    user_id uuid PRIMARY KEY,
    secret_enc bytea NOT NULL,
    nonce bytea NOT NULL,
    enabled_at timestamptz,
    last_step bigint NOT NULL DEFAULT 0,
    failed_count integer NOT NULL DEFAULT 0,
    failed_since timestamptz,
    locked_until timestamptz,
    created_at timestamptz NOT NULL,
    CONSTRAINT staff_totp_user_fkey FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

CREATE TABLE staff_recovery_codes (
    user_id uuid NOT NULL,
    code_hmac bytea NOT NULL,
    used_at timestamptz,
    CONSTRAINT staff_recovery_codes_pkey PRIMARY KEY (user_id, code_hmac),
    CONSTRAINT staff_recovery_codes_user_fkey FOREIGN KEY (user_id)
        REFERENCES users (id) ON DELETE CASCADE
);

ALTER TABLE sessions ADD COLUMN two_factor_at timestamptz;

ALTER TABLE otp_codes ADD COLUMN account_type text NOT NULL DEFAULT 'learner'
    CONSTRAINT otp_codes_account_type_check CHECK (account_type IN ('learner', 'staff'));

ALTER TABLE users ADD COLUMN locked_reason text
    CONSTRAINT users_locked_reason_check CHECK (char_length(locked_reason) <= 200);

CREATE INDEX users_newest_idx ON users (created_at DESC, id DESC);

CREATE TABLE groups (
    id uuid PRIMARY KEY,
    name text NOT NULL,
    limits jsonb NOT NULL DEFAULT '{}',
    flags jsonb NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE UNIQUE INDEX groups_name_key ON groups (lower(name));

CREATE TABLE user_groups (
    user_id uuid NOT NULL,
    group_id uuid NOT NULL,
    expires_at timestamptz,
    CONSTRAINT user_groups_pkey PRIMARY KEY (user_id, group_id),
    CONSTRAINT user_groups_user_fkey FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT user_groups_group_fkey FOREIGN KEY (group_id)
        REFERENCES groups (id) ON DELETE RESTRICT
);

CREATE INDEX user_groups_group_idx ON user_groups (group_id);

INSERT INTO groups (id, name, created_at, updated_at) VALUES
    ('01900000-0000-7000-8000-000000000001', 'Free', now(), now()),
    ('01900000-0000-7000-8000-000000000002', 'Pro', now(), now()),
    ('01900000-0000-7000-8000-000000000003', 'Beta', now(), now());
