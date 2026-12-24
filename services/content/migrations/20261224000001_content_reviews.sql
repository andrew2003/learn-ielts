-- Review of contributed and reported tests (F14-R01). A test is private until its owner offers
-- it; approval only records `shared_at`. Nothing here widens who may read a test.

ALTER TABLE tests ADD COLUMN shared_at timestamptz;

-- One entry of the moderators' queue: a contribution of a test, or the reports about one target.
CREATE TABLE review_items (
    id uuid PRIMARY KEY,
    kind text NOT NULL,
    test_id uuid NOT NULL,
    target_type text NOT NULL,
    target_id uuid NOT NULL,
    priority smallint NOT NULL,
    state text NOT NULL DEFAULT 'open',
    contributor_id uuid,
    claimed_by uuid,
    claimed_until timestamptz,
    decided_by uuid,
    decided_at timestamptz,
    reason text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT review_items_kind_check CHECK (kind IN ('contribution', 'report')),
    CONSTRAINT review_items_target_check CHECK (target_type IN ('test', 'question')),
    CONSTRAINT review_items_priority_check CHECK (priority BETWEEN 1 AND 4),
    CONSTRAINT review_items_state_check CHECK (state IN ('open', 'approved', 'returned', 'rejected', 'cancelled')),
    CONSTRAINT review_items_claim_check CHECK ((claimed_by IS NULL) = (claimed_until IS NULL)),
    CONSTRAINT review_items_reason_check CHECK (reason IS NULL OR char_length(reason) <= 500),
    CONSTRAINT review_items_test_fkey FOREIGN KEY (test_id) REFERENCES tests (id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX review_items_open_key ON review_items (kind, target_id) WHERE state = 'open';
CREATE INDEX review_items_queue_idx ON review_items (priority, created_at, id) WHERE state = 'open';
CREATE INDEX review_items_test_idx ON review_items (test_id);

CREATE TABLE content_reports (
    id uuid PRIMARY KEY,
    item_id uuid NOT NULL,
    reporter_id uuid NOT NULL,
    reason text NOT NULL,
    detail text,
    suggested jsonb,
    created_at timestamptz NOT NULL,
    CONSTRAINT content_reports_reason_check
        CHECK (reason IN ('copyright', 'wrong_answer', 'wrong_content', 'bad_audio', 'other')),
    CONSTRAINT content_reports_detail_check CHECK (detail IS NULL OR char_length(detail) <= 1000),
    CONSTRAINT content_reports_suggested_check CHECK (suggested IS NULL OR jsonb_typeof(suggested) = 'array'),
    CONSTRAINT content_reports_item_fkey FOREIGN KEY (item_id) REFERENCES review_items (id) ON DELETE CASCADE,
    CONSTRAINT content_reports_once_key UNIQUE (item_id, reporter_id, reason)
);

CREATE INDEX content_reports_reporter_idx ON content_reports (reporter_id, created_at);

-- Append only. No foreign key: the history outlives a purged test.
CREATE TABLE review_log (
    id bigserial PRIMARY KEY,
    at timestamptz NOT NULL,
    item_id uuid,
    test_id uuid NOT NULL,
    action text NOT NULL,
    actor uuid NOT NULL,
    note text
);

CREATE INDEX review_log_test_idx ON review_log (test_id, id);
