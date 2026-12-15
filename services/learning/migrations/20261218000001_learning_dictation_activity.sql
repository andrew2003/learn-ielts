-- Dictation results with the learner's level, and the intervals of study time. Every table holds
-- the owner in `user_id` and every query filters on it.

-- One level per learner; the streaks are the sentences in a row that count toward a change.
CREATE TABLE dictation_state (
    user_id uuid PRIMARY KEY,
    level text NOT NULL DEFAULT 'words',
    up_streak smallint NOT NULL DEFAULT 0,
    down_streak smallint NOT NULL DEFAULT 0,
    updated_at timestamptz NOT NULL,
    CONSTRAINT dictation_state_level_check CHECK (level IN ('words', 'half', 'full')),
    CONSTRAINT dictation_state_up_check CHECK (up_streak BETWEEN 0 AND 3),
    CONSTRAINT dictation_state_down_check CHECK (down_streak BETWEEN 0 AND 3)
);

-- One row per dictated sentence. `op_id` is the identity of the send: a repeat finds its row.
-- `input` is the learner's own typed text: never logged, never in an event.
CREATE TABLE dictation_results (
    user_id uuid NOT NULL,
    op_id uuid NOT NULL,
    section_id uuid NOT NULL,
    sentence_id uuid NOT NULL,
    level text NOT NULL,
    input text NOT NULL,
    total smallint NOT NULL,
    correct smallint NOT NULL,
    missing smallint NOT NULL,
    extra smallint NOT NULL,
    misspelled smallint NOT NULL,
    wrong_form smallint NOT NULL,
    ratio numeric(4,3) NOT NULL,
    hints_used smallint NOT NULL,
    duration_ms integer NOT NULL,
    next_level text NOT NULL,
    change text NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, op_id),
    CONSTRAINT dictation_results_level_check CHECK (level IN ('words', 'half', 'full')),
    CONSTRAINT dictation_results_next_level_check CHECK (next_level IN ('words', 'half', 'full')),
    CONSTRAINT dictation_results_change_check CHECK (change IN ('raise', 'lower', 'keep')),
    CONSTRAINT dictation_results_total_check CHECK (total >= 1),
    CONSTRAINT dictation_results_counts_check CHECK (
        correct >= 0 AND missing >= 0 AND extra >= 0 AND misspelled >= 0 AND wrong_form >= 0
    ),
    CONSTRAINT dictation_results_ratio_check CHECK (ratio BETWEEN 0 AND 1),
    CONSTRAINT dictation_results_hints_check CHECK (hints_used BETWEEN 0 AND 3),
    CONSTRAINT dictation_results_duration_check CHECK (duration_ms >= 0),
    CONSTRAINT dictation_results_input_check CHECK (char_length(input) <= 500)
);

CREATE INDEX dictation_results_section_idx ON dictation_results (user_id, section_id, created_at);

-- Spans of study sent by the web. Minutes are the union of a learner's spans, so two devices at
-- once count once. No answer or text of the learner is kept here.
CREATE TABLE activity_intervals (
    user_id uuid NOT NULL,
    op_id uuid NOT NULL,
    device text NOT NULL,
    kind text NOT NULL,
    ref_type text,
    ref_id uuid,
    from_at timestamptz NOT NULL,
    to_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, op_id),
    CONSTRAINT activity_intervals_range_check CHECK (from_at < to_at),
    CONSTRAINT activity_intervals_kind_check CHECK (kind ~ '^[a-z][a-z_]*$'),
    CONSTRAINT activity_intervals_ref_check CHECK ((ref_type IS NULL) = (ref_id IS NULL)),
    CONSTRAINT activity_intervals_device_check CHECK (char_length(device) BETWEEN 1 AND 100)
);

CREATE INDEX activity_intervals_period_idx ON activity_intervals (user_id, from_at, to_at);
