-- Stored speech of a word or a sentence. One row per owner, voice and text: the text itself is
-- never kept, only its hash and length. `owner_key` is the user, or the nil UUID for text the
-- system wrote; `owner_user_id` is null for the system.

CREATE TABLE tts_audio (
    id uuid PRIMARY KEY,
    owner_key uuid NOT NULL,
    owner_user_id uuid,
    voice_id text NOT NULL,
    text_sha256 text NOT NULL,
    unit text NOT NULL,
    char_count integer NOT NULL,
    object_key text NOT NULL,
    content_type text NOT NULL,
    byte_size integer NOT NULL,
    duration_ms integer NOT NULL,
    provider text NOT NULL,
    model text NOT NULL,
    profile_version integer NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT tts_audio_cache_key UNIQUE (owner_key, voice_id, text_sha256),
    CONSTRAINT tts_audio_owner_check CHECK (
        (owner_user_id IS NULL AND owner_key = '00000000-0000-0000-0000-000000000000'::uuid)
        OR (owner_user_id IS NOT NULL AND owner_user_id = owner_key)
    ),
    CONSTRAINT tts_audio_voice_check CHECK (voice_id ~ '^[a-z0-9][a-z0-9_-]{0,39}$'),
    CONSTRAINT tts_audio_hash_check CHECK (text_sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT tts_audio_unit_check CHECK (unit IN ('word', 'sentence')),
    CONSTRAINT tts_audio_chars_check CHECK (char_count BETWEEN 1 AND 500),
    CONSTRAINT tts_audio_type_check CHECK (content_type IN ('audio/wav', 'audio/mpeg')),
    CONSTRAINT tts_audio_size_check CHECK (byte_size BETWEEN 1 AND 5242880),
    CONSTRAINT tts_audio_duration_check CHECK (duration_ms BETWEEN 1 AND 120000),
    CONSTRAINT tts_audio_version_check CHECK (profile_version >= 1)
);
