-- The steps a new profile version goes through before it is used, the fallback of a task, and
-- what a job needs to run a second time, move to the fallback or wait for its provider.
-- Versions in `ai_profiles` stay immutable; where a version is on its way is kept beside it.

CREATE TABLE ai_profile_flow (
    task text NOT NULL,
    version integer NOT NULL,
    stage text NOT NULL,
    percent integer,
    shadow_limit integer,
    started_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (task, version),
    FOREIGN KEY (task, version) REFERENCES ai_profiles (task, version),
    CONSTRAINT ai_profile_flow_stage_check CHECK (stage IN
        ('draft', 'capability', 'calibration', 'shadow', 'canary', 'active', 'discarded')),
    CONSTRAINT ai_profile_flow_percent_check CHECK (percent BETWEEN 1 AND 50),
    CONSTRAINT ai_profile_flow_shadow_limit_check CHECK (shadow_limit BETWEEN 1 AND 100)
);

-- One version of a task on its way at a time.
CREATE UNIQUE INDEX ai_profile_flow_candidate ON ai_profile_flow (task)
    WHERE stage IN ('capability', 'calibration', 'shadow', 'canary');

CREATE TABLE ai_profile_step_log (
    id bigserial PRIMARY KEY,
    at timestamptz NOT NULL,
    task text NOT NULL,
    version integer NOT NULL,
    step text NOT NULL,
    outcome text NOT NULL,
    reason_code text,
    actor text NOT NULL,
    CONSTRAINT ai_profile_step_log_outcome_check CHECK (outcome IN ('pass', 'fail', 'skipped'))
);

CREATE INDEX ai_profile_step_log_version_idx ON ai_profile_step_log (task, version, id);

CREATE TABLE ai_task_settings (
    task text PRIMARY KEY,
    fallback_version integer,
    updated_at timestamptz NOT NULL,
    updated_by text NOT NULL,
    FOREIGN KEY (task, fallback_version) REFERENCES ai_profiles (task, version)
);

ALTER TABLE jobs ADD COLUMN shadow_of uuid REFERENCES jobs (id);
ALTER TABLE jobs ADD COLUMN fallback_profile jsonb;
ALTER TABLE jobs ADD COLUMN use_fallback boolean NOT NULL DEFAULT false;
ALTER TABLE jobs ADD COLUMN waits integer NOT NULL DEFAULT 0;

CREATE INDEX jobs_version_idx ON jobs (kind, profile_version) WHERE profile_version IS NOT NULL;

ALTER TABLE ai_profile_log DROP CONSTRAINT ai_profile_log_action_check;
ALTER TABLE ai_profile_log ADD CONSTRAINT ai_profile_log_action_check
    CHECK (action IN ('seed', 'set', 'rollback', 'activate'));

CREATE TABLE admin_idempotency (
    actor uuid NOT NULL,
    key uuid NOT NULL,
    request_hash bytea NOT NULL,
    status integer NOT NULL,
    body jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (actor, key)
);
