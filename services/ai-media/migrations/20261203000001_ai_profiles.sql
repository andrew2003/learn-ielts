-- AI profiles: which provider, model and prompt version each AI task uses. A version is an
-- immutable row; the active one is a pointer, so going back never deletes anything.

CREATE TABLE ai_profiles (
    task text NOT NULL,
    version integer NOT NULL,
    provider text NOT NULL,
    model text NOT NULL,
    params jsonb NOT NULL DEFAULT '{}'::jsonb,
    prompt_version integer NOT NULL,
    mode text NOT NULL,
    limits jsonb NOT NULL DEFAULT '{}'::jsonb,
    fallback text,
    created_at timestamptz NOT NULL,
    created_by text NOT NULL,
    reason text,
    PRIMARY KEY (task, version),
    CONSTRAINT ai_profiles_version_check CHECK (version >= 1),
    CONSTRAINT ai_profiles_prompt_version_check CHECK (prompt_version >= 1),
    CONSTRAINT ai_profiles_params_check CHECK (octet_length(params::text) <= 2048),
    CONSTRAINT ai_profiles_reason_check CHECK (char_length(reason) <= 200)
);

CREATE TABLE ai_profile_active (
    task text PRIMARY KEY,
    version integer NOT NULL,
    FOREIGN KEY (task, version) REFERENCES ai_profiles (task, version)
);

CREATE TABLE ai_profile_log (
    id bigserial PRIMARY KEY,
    at timestamptz NOT NULL,
    task text NOT NULL,
    action text NOT NULL,
    from_version integer,
    to_version integer NOT NULL,
    actor text NOT NULL,
    reason text,
    CONSTRAINT ai_profile_log_action_check CHECK (action IN ('seed', 'set', 'rollback'))
);

CREATE INDEX ai_profile_log_task_idx ON ai_profile_log (task, id);
