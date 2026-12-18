-- A copy of the study profile that `identity` owns: the time zone and the daily plan of each
-- learner. Kept so that a page does not wait for another service; `stale` says the copy must be
-- asked for again. Learner data: deleted by `user_id` with the account.

CREATE TABLE learner_profiles (
    user_id uuid PRIMARY KEY,
    version integer NOT NULL,
    tz text NOT NULL,
    locale text NOT NULL,
    minutes_per_day smallint NOT NULL,
    days_per_week smallint NOT NULL,
    weakest_skill text,
    exam_date date,
    stale boolean NOT NULL DEFAULT false,
    fetched_at timestamptz NOT NULL,
    CONSTRAINT learner_profiles_version_check CHECK (version >= 0),
    CONSTRAINT learner_profiles_tz_check CHECK (char_length(tz) BETWEEN 1 AND 64),
    CONSTRAINT learner_profiles_minutes_check CHECK (minutes_per_day BETWEEN 5 AND 240),
    CONSTRAINT learner_profiles_days_check CHECK (days_per_week BETWEEN 1 AND 7),
    CONSTRAINT learner_profiles_skill_check CHECK (
        weakest_skill IS NULL OR weakest_skill IN ('listening', 'reading', 'writing', 'speaking')
    )
);
