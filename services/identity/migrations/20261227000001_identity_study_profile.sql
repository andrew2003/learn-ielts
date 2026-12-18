CREATE TABLE user_profiles (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    current_band jsonb NOT NULL DEFAULT '{}',
    target_band jsonb NOT NULL DEFAULT '{}',
    exam_date date,
    weakest_skill text,
    minutes_per_day integer,
    days_per_week integer,
    onboarding_done boolean NOT NULL DEFAULT false,
    version integer NOT NULL DEFAULT 1,
    updated_at timestamptz NOT NULL,
    CONSTRAINT user_profiles_current_band_check
        CHECK (jsonb_typeof(current_band) = 'object' AND octet_length(current_band::text) <= 256),
    CONSTRAINT user_profiles_target_band_check
        CHECK (jsonb_typeof(target_band) = 'object' AND octet_length(target_band::text) <= 256),
    CONSTRAINT user_profiles_weakest_skill_check
        CHECK (weakest_skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT user_profiles_minutes_check CHECK (minutes_per_day BETWEEN 5 AND 240),
    CONSTRAINT user_profiles_days_check CHECK (days_per_week BETWEEN 1 AND 7),
    CONSTRAINT user_profiles_version_check CHECK (version >= 1)
);

CREATE TABLE user_settings (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    explain_lang text NOT NULL DEFAULT 'vi',
    reminder_time text,
    theme text NOT NULL DEFAULT 'system',
    font_scale integer NOT NULL DEFAULT 100,
    shortcuts boolean NOT NULL DEFAULT true,
    diagnose_limit integer NOT NULL DEFAULT 5,
    transcript_after_replays integer NOT NULL DEFAULT 2,
    dictation_level text NOT NULL DEFAULT 'auto',
    voice_id uuid,
    version integer NOT NULL DEFAULT 1,
    updated_at timestamptz NOT NULL,
    CONSTRAINT user_settings_explain_lang_check CHECK (explain_lang IN ('vi', 'en', 'both')),
    CONSTRAINT user_settings_reminder_time_check
        CHECK (reminder_time ~ '^([01][0-9]|2[0-3]):[0-5][0-9]$'),
    CONSTRAINT user_settings_theme_check CHECK (theme IN ('light', 'dark', 'system')),
    CONSTRAINT user_settings_font_scale_check CHECK (font_scale IN (90, 100, 115, 130)),
    CONSTRAINT user_settings_diagnose_limit_check CHECK (diagnose_limit BETWEEN 1 AND 40),
    CONSTRAINT user_settings_transcript_check CHECK (transcript_after_replays BETWEEN 0 AND 5),
    CONSTRAINT user_settings_dictation_check CHECK (dictation_level IN ('auto', 'words', 'half', 'full')),
    CONSTRAINT user_settings_version_check CHECK (version >= 1)
);
