-- The study plan a learner saved (F10-R12), and in the profile copy the declared bands and
-- whether the minutes and days were chosen by the learner. Existing copies have neither, so
-- they are asked for again. Learner data: deleted by `user_id` with the account.

CREATE TABLE study_plans (
    user_id uuid PRIMARY KEY,
    sessions_per_week smallint NOT NULL,
    minutes smallint NOT NULL,
    target_date date,
    updated_at timestamptz NOT NULL,
    CONSTRAINT study_plans_sessions_check CHECK (sessions_per_week BETWEEN 1 AND 14),
    CONSTRAINT study_plans_minutes_check CHECK (minutes BETWEEN 5 AND 240)
);

ALTER TABLE learner_profiles
    ADD COLUMN current_band real,
    ADD COLUMN current_listening real,
    ADD COLUMN target_band real,
    ADD COLUMN target_listening real,
    ADD COLUMN chosen_minutes boolean NOT NULL DEFAULT false,
    ADD COLUMN chosen_days boolean NOT NULL DEFAULT false;

UPDATE learner_profiles SET stale = true;
