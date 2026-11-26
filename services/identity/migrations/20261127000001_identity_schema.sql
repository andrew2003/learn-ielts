-- Accounts, roles, devices, sessions, refresh tokens, sign-in codes and idempotency keys.
-- Learner and staff are separate accounts: the same email may exist once in each type.

CREATE TABLE users (
    id uuid PRIMARY KEY,
    account_type text NOT NULL,
    email text NOT NULL,
    display_name text,
    tz text NOT NULL DEFAULT 'Asia/Ho_Chi_Minh',
    locale text NOT NULL DEFAULT 'vi',
    status text NOT NULL DEFAULT 'active',
    version integer NOT NULL DEFAULT 1,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT users_account_type_check CHECK (account_type IN ('learner', 'staff')),
    CONSTRAINT users_locale_check CHECK (locale IN ('vi', 'en')),
    CONSTRAINT users_status_check CHECK (status IN ('active', 'locked', 'pending_deletion')),
    CONSTRAINT users_email_lower_check CHECK (email = lower(email)),
    CONSTRAINT users_email_trimmed_check CHECK (email = btrim(email)),
    CONSTRAINT users_email_type_key UNIQUE (email, account_type),
    CONSTRAINT users_id_type_key UNIQUE (id, account_type)
);

CREATE TABLE user_roles (
    user_id uuid NOT NULL,
    account_type text NOT NULL,
    role text NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT user_roles_pkey PRIMARY KEY (user_id, role),
    CONSTRAINT user_roles_role_check CHECK (role IN ('learner', 'moderator', 'admin')),
    CONSTRAINT user_roles_user_fkey FOREIGN KEY (user_id, account_type)
        REFERENCES users (id, account_type) ON DELETE CASCADE,
    CONSTRAINT user_roles_account_role_check CHECK (
        (account_type = 'learner' AND role = 'learner')
        OR (account_type = 'staff' AND role IN ('moderator', 'admin'))
    )
);

CREATE TABLE devices (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    name text NOT NULL,
    platform text NOT NULL,
    app_version text NOT NULL,
    created_at timestamptz NOT NULL,
    last_used_at timestamptz NOT NULL,
    CONSTRAINT devices_user_fkey FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

CREATE INDEX devices_user_last_used_idx ON devices (user_id, last_used_at DESC, id DESC);

CREATE TABLE sessions (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    device_id uuid NOT NULL,
    created_at timestamptz NOT NULL,
    last_refreshed_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    revoked_reason text,
    current_token_hash bytea NOT NULL,
    previous_token_hash bytea,
    rotated_at timestamptz,
    CONSTRAINT sessions_user_fkey FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT sessions_device_fkey FOREIGN KEY (device_id) REFERENCES devices (id) ON DELETE CASCADE,
    CONSTRAINT sessions_device_key UNIQUE (device_id),
    CONSTRAINT sessions_revoked_reason_check CHECK (
        revoked_reason IS NULL
        OR revoked_reason IN ('logout', 'remote_logout', 'refresh_reused', 'admin')
    ),
    CONSTRAINT sessions_revoked_pair_check CHECK ((revoked_at IS NULL) = (revoked_reason IS NULL))
);

CREATE INDEX sessions_live_user_idx ON sessions (user_id) WHERE revoked_at IS NULL;
CREATE INDEX sessions_revoked_at_idx ON sessions (revoked_at) WHERE revoked_at IS NOT NULL;

CREATE TABLE refresh_tokens (
    token_hash bytea PRIMARY KEY,
    session_id uuid NOT NULL,
    issued_at timestamptz NOT NULL,
    rotated_at timestamptz,
    CONSTRAINT refresh_tokens_session_fkey FOREIGN KEY (session_id)
        REFERENCES sessions (id) ON DELETE CASCADE
);

CREATE INDEX refresh_tokens_session_idx ON refresh_tokens (session_id);

CREATE TABLE otp_codes (
    challenge_id uuid PRIMARY KEY,
    email text NOT NULL,
    locale text NOT NULL,
    code_hmac bytea NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    attempts integer NOT NULL DEFAULT 0,
    consumed_at timestamptz,
    canceled_at timestamptz,
    mail_failed_at timestamptz,
    CONSTRAINT otp_codes_locale_check CHECK (locale IN ('vi', 'en')),
    CONSTRAINT otp_codes_attempts_check CHECK (attempts BETWEEN 0 AND 5)
);

CREATE INDEX otp_codes_email_created_idx ON otp_codes (email, created_at);
CREATE INDEX otp_codes_created_idx ON otp_codes (created_at);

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
