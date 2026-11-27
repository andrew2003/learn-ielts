-- The server clock of an attempt: pauses, a leave, a hidden tab, the last audio position, the
-- retry of a grade that waits for content, and the log of exam-flow events from the client.

ALTER TABLE attempts
    ADD COLUMN interrupted_at timestamptz,              -- start of the current pause; null when not paused
    ADD COLUMN left_at timestamptz,                     -- the learner pressed Leave; null once they are back
    ADD COLUMN tab_hidden_since timestamptz,            -- the tab was reported hidden at this time; null when visible
    ADD COLUMN audio_pos_ms integer,                    -- last audio position the client reported, play timeline
    ADD COLUMN grade_retry_at timestamptz,              -- when a grade that waits for content is tried again
    ADD COLUMN grade_attempts integer NOT NULL DEFAULT 0, -- failed tries to grade; drives the back-off
    ADD CONSTRAINT attempts_audio_pos_check CHECK (audio_pos_ms IS NULL OR audio_pos_ms >= 0),
    ADD CONSTRAINT attempts_grade_attempts_check CHECK (grade_attempts >= 0);

-- The sweeper looks at the attempts that are still open, by deadline and by sign of life.
CREATE INDEX attempts_open_deadline_idx ON attempts (deadline_at)
    WHERE state IN ('listening', 'review_2min', 'interrupted');
CREATE INDEX attempts_open_last_seen_idx ON attempts (lease_last_seen_at)
    WHERE state IN ('sound_check', 'listening', 'review_2min', 'interrupted');
-- Attempts that are closed and wait for a grade.
CREATE INDEX attempts_waiting_grade_idx ON attempts (grade_retry_at NULLS FIRST)
    WHERE state IN ('submitted', 'expired') AND started_at IS NOT NULL;

-- One row per exam-flow event of the client (the `seq` is the client's, per attempt).
CREATE TABLE attempt_events (
    attempt_id uuid NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
    seq integer NOT NULL,                   -- client sequence number, 1, 2, 3 ...
    type text NOT NULL,                     -- which step the client reported
    client_ts timestamptz NOT NULL,         -- the client's clock; stored, never used for the exam clock
    received_at timestamptz NOT NULL,       -- the server's clock
    CONSTRAINT attempt_events_pkey PRIMARY KEY (attempt_id, seq),
    CONSTRAINT attempt_events_seq_check CHECK (seq >= 1),
    CONSTRAINT attempt_events_type_check CHECK (
        type IN ('sound_check_passed', 'audio_ready', 'exam_started', 'audio_ended', 'tab_hidden',
                 'tab_visible')
    )
);
