-- The recorded sound of word cards, one row per card and accent. `job_id` is set while
-- `ai-media` is making it; only the id of the sound is kept, a link is asked for on each read.

CREATE TABLE card_audio (
    card_id uuid NOT NULL,
    user_id uuid NOT NULL,
    accent text NOT NULL CONSTRAINT card_audio_accent_check CHECK (accent IN ('british', 'american')),
    audio_id uuid,
    job_id uuid,
    state text NOT NULL DEFAULT 'pending'
        CONSTRAINT card_audio_state_check CHECK (state IN ('pending', 'ready', 'none')),
    tries integer NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL,
    claimed_until timestamptz,
    PRIMARY KEY (card_id, accent),
    FOREIGN KEY (card_id, user_id) REFERENCES cards (id, user_id) ON DELETE CASCADE
);

CREATE INDEX card_audio_due_idx ON card_audio (next_at) WHERE state <> 'ready';
CREATE INDEX card_audio_user_idx ON card_audio (user_id);
