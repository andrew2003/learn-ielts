-- Uploads in parts, straight to the file store. The object key is made from ids only; the
-- user's file name never reaches a key or an address.

CREATE TABLE uploads (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL,
    filename text NOT NULL,
    kind text NOT NULL,
    format text,
    size_bytes bigint NOT NULL,
    sha256 text NOT NULL,
    part_size_bytes bigint NOT NULL,
    part_count integer NOT NULL,
    object_key text NOT NULL,
    s3_upload_id text,
    state text NOT NULL,
    reject_code text,
    file_id uuid,
    expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT uploads_filename_check CHECK (char_length(filename) BETWEEN 1 AND 255),
    CONSTRAINT uploads_kind_check CHECK (kind IN ('pdf', 'word', 'image', 'audio')),
    CONSTRAINT uploads_format_check CHECK (
        format IS NULL OR format IN ('pdf', 'docx', 'png', 'jpeg', 'webp', 'mp3', 'wav', 'm4a')
    ),
    CONSTRAINT uploads_size_check CHECK (size_bytes >= 1),
    CONSTRAINT uploads_sha256_check CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT uploads_part_size_check CHECK (part_size_bytes >= 1 AND part_count >= 1),
    CONSTRAINT uploads_state_check CHECK (state IN ('open', 'complete', 'cancelled', 'rejected')),
    CONSTRAINT uploads_file_check CHECK (state <> 'complete' OR file_id IS NOT NULL),
    CONSTRAINT uploads_owner_fkey FOREIGN KEY (file_id, owner_id) REFERENCES files (id, owner_id)
);

CREATE UNIQUE INDEX uploads_open_file_key ON uploads (owner_id, sha256, size_bytes)
    WHERE state = 'open';
CREATE INDEX uploads_owner_state_idx ON uploads (owner_id, state);
CREATE INDEX uploads_file_idx ON uploads (file_id) WHERE file_id IS NOT NULL;

CREATE TABLE idempotency_keys (
    scope uuid NOT NULL,
    method text NOT NULL,
    path text NOT NULL,
    key uuid NOT NULL,
    request_hash bytea NOT NULL,
    state text NOT NULL,
    status integer,
    body jsonb,
    created_at timestamptz NOT NULL,
    CONSTRAINT idempotency_keys_pkey PRIMARY KEY (scope, method, path, key),
    CONSTRAINT idempotency_keys_state_check CHECK (state IN ('in_progress', 'done'))
);

CREATE INDEX idempotency_keys_created_idx ON idempotency_keys (created_at);
