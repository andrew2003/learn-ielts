-- The import state machine: one import, its files, its steps and the page images the pages
-- step makes. A step keeps its own result, so a failed step runs again alone.

CREATE TABLE imports (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL,
    kind text NOT NULL,
    state text NOT NULL DEFAULT 'uploaded',
    selected_tests integer[] NOT NULL DEFAULT '{}',
    youtube_video_id text,
    files_digest bytea NOT NULL,
    revision integer NOT NULL DEFAULT 1,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    deleted_at timestamptz,
    CONSTRAINT imports_kind_check CHECK (kind IN ('test', 'book', 'speaking_set')),
    CONSTRAINT imports_state_check CHECK (state IN (
        'uploaded', 'checked', 'paged', 'tests_detected', 'tests_selected', 'recognized',
        'transcribed', 'aligned', 'preview', 'completed', 'failed', 'rejected'
    )),
    CONSTRAINT imports_digest_check CHECK (octet_length(files_digest) = 32),
    CONSTRAINT imports_video_check CHECK (youtube_video_id IS NULL OR youtube_video_id ~ '^[A-Za-z0-9_-]{11}$'),
    CONSTRAINT imports_revision_check CHECK (revision >= 1)
);

-- Two simultaneous imports of the same files end in one row; the other gets the existing id.
CREATE UNIQUE INDEX imports_owner_digest_key ON imports (owner_id, files_digest)
    WHERE deleted_at IS NULL;
CREATE INDEX imports_owner_created_idx ON imports (owner_id, created_at DESC, id DESC)
    WHERE deleted_at IS NULL;

CREATE TABLE import_files (
    import_id uuid NOT NULL,
    file_id uuid NOT NULL,
    slot integer NOT NULL,
    audio_test integer,
    audio_part integer,
    CONSTRAINT import_files_pkey PRIMARY KEY (import_id, file_id),
    CONSTRAINT import_files_slot_check CHECK (slot >= 1),
    CONSTRAINT import_files_audio_check CHECK (
        (audio_test IS NULL AND audio_part IS NULL)
        OR (audio_test >= 1 AND audio_part BETWEEN 1 AND 4)
    ),
    CONSTRAINT import_files_import_fkey FOREIGN KEY (import_id) REFERENCES imports (id) ON DELETE CASCADE,
    CONSTRAINT import_files_file_fkey FOREIGN KEY (file_id) REFERENCES files (id),
    CONSTRAINT import_files_slot_key UNIQUE (import_id, slot)
);

CREATE UNIQUE INDEX import_files_audio_key ON import_files (import_id, audio_test, audio_part)
    WHERE audio_test IS NOT NULL;
CREATE INDEX import_files_file_idx ON import_files (file_id);

CREATE TABLE import_steps (
    import_id uuid NOT NULL,
    name text NOT NULL,
    scope text NOT NULL DEFAULT '',
    status text NOT NULL,
    attempt integer NOT NULL DEFAULT 0,
    input_hash bytea,
    output_hash bytea,
    result jsonb,
    code text,
    retryable boolean,
    warnings integer NOT NULL DEFAULT 0,
    started_at timestamptz,
    finished_at timestamptz,
    CONSTRAINT import_steps_pkey PRIMARY KEY (import_id, name, scope),
    CONSTRAINT import_steps_name_check CHECK (name IN (
        'checked', 'paged', 'tests_detected', 'tests_selected', 'recognized', 'transcribed',
        'aligned', 'preview'
    )),
    CONSTRAINT import_steps_status_check CHECK (status IN ('pending', 'running', 'done', 'failed', 'skipped')),
    CONSTRAINT import_steps_attempt_check CHECK (attempt >= 0),
    CONSTRAINT import_steps_warnings_check CHECK (warnings >= 0),
    CONSTRAINT import_steps_result_check CHECK (result IS NULL OR octet_length(result::text) <= 16384),
    CONSTRAINT import_steps_import_fkey FOREIGN KEY (import_id) REFERENCES imports (id) ON DELETE CASCADE
);

CREATE TABLE import_pages (
    id uuid PRIMARY KEY,
    import_id uuid NOT NULL,
    file_id uuid NOT NULL,
    pdf_page integer NOT NULL,
    printed_number text,
    rotation integer NOT NULL DEFAULT 0,
    storage_key text NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT import_pages_page_check CHECK (pdf_page >= 1),
    CONSTRAINT import_pages_rotation_check CHECK (rotation IN (0, 90, 180, 270)),
    CONSTRAINT import_pages_import_fkey FOREIGN KEY (import_id) REFERENCES imports (id) ON DELETE CASCADE,
    CONSTRAINT import_pages_file_fkey FOREIGN KEY (file_id) REFERENCES files (id),
    CONSTRAINT import_pages_page_key UNIQUE (import_id, file_id, pdf_page)
);
