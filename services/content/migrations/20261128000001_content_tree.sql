-- The exam library: books, tests, sections, versions, question groups, questions, answers by
-- source, audio, transcripts and evidence. Ids are made by the service (UUIDv7).
-- Cascades stay inside one tree (a version to its groups, questions and answers); nothing
-- cascades from a test to a file.

CREATE TABLE test_sets (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL,
    title text NOT NULL,
    source_kind text NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    deleted_at timestamptz,
    CONSTRAINT test_sets_title_check CHECK (char_length(title) BETWEEN 1 AND 200),
    CONSTRAINT test_sets_source_kind_check CHECK (source_kind IN ('official', 'practice', 'user_upload', 'ai_made')),
    CONSTRAINT test_sets_id_owner_key UNIQUE (id, owner_id)
);

CREATE INDEX test_sets_owner_created_idx ON test_sets (owner_id, created_at DESC, id DESC)
    WHERE deleted_at IS NULL;

CREATE TABLE tests (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL,
    test_set_id uuid,
    number integer,
    title text NOT NULL,
    source_kind text NOT NULL,
    trust text NOT NULL DEFAULT 'unverified',
    visibility text NOT NULL DEFAULT 'private',
    state text NOT NULL DEFAULT 'draft',
    withdrawn_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    deleted_at timestamptz,
    CONSTRAINT tests_number_check CHECK (number IS NULL OR number >= 1),
    CONSTRAINT tests_title_check CHECK (char_length(title) BETWEEN 1 AND 200),
    CONSTRAINT tests_source_kind_check CHECK (source_kind IN ('official', 'practice', 'user_upload', 'ai_made')),
    CONSTRAINT tests_trust_check CHECK (trust IN ('official', 'recalled', 'unverified')),
    CONSTRAINT tests_visibility_check CHECK (visibility IN ('private', 'contribute')),
    CONSTRAINT tests_state_check CHECK (state IN ('draft', 'complete')),
    CONSTRAINT tests_book_number_check CHECK (test_set_id IS NULL OR number IS NOT NULL),
    CONSTRAINT tests_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT tests_test_set_fkey FOREIGN KEY (test_set_id, owner_id)
        REFERENCES test_sets (id, owner_id)
);

CREATE UNIQUE INDEX tests_book_number_key ON tests (test_set_id, number)
    WHERE test_set_id IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX tests_owner_created_idx ON tests (owner_id, created_at DESC, id DESC)
    WHERE deleted_at IS NULL;

CREATE TABLE sections (
    id uuid PRIMARY KEY,
    test_id uuid NOT NULL,
    skill text NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT sections_skill_check CHECK (skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT sections_test_fkey FOREIGN KEY (test_id) REFERENCES tests (id) ON DELETE CASCADE,
    CONSTRAINT sections_test_skill_key UNIQUE (test_id, skill)
);

CREATE TABLE section_versions (
    id uuid PRIMARY KEY,
    section_id uuid NOT NULL,
    number integer NOT NULL,
    state text NOT NULL,
    revision integer NOT NULL DEFAULT 1,
    import_id uuid,
    created_at timestamptz NOT NULL,
    locked_at timestamptz,
    CONSTRAINT section_versions_number_check CHECK (number >= 1),
    CONSTRAINT section_versions_state_check CHECK (state IN ('draft', 'complete')),
    CONSTRAINT section_versions_revision_check CHECK (revision >= 1),
    CONSTRAINT section_versions_locked_check CHECK ((state = 'complete') = (locked_at IS NOT NULL)),
    CONSTRAINT section_versions_section_fkey FOREIGN KEY (section_id) REFERENCES sections (id) ON DELETE CASCADE,
    CONSTRAINT section_versions_number_key UNIQUE (section_id, number)
);

CREATE UNIQUE INDEX section_versions_one_draft_key ON section_versions (section_id)
    WHERE state = 'draft';
CREATE INDEX section_versions_import_idx ON section_versions (import_id)
    WHERE import_id IS NOT NULL;

CREATE TABLE files (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL,
    kind text NOT NULL,
    format text NOT NULL,
    original_name text NOT NULL,
    size_bytes bigint NOT NULL,
    sha256 text NOT NULL,
    storage_key text NOT NULL,
    scan_state text NOT NULL DEFAULT 'unscanned',
    pages integer,
    duration_ms integer,
    created_at timestamptz NOT NULL,
    deleted_at timestamptz,
    CONSTRAINT files_kind_check CHECK (kind IN ('pdf', 'word', 'image', 'audio')),
    CONSTRAINT files_format_check CHECK (format IN ('pdf', 'docx', 'png', 'jpeg', 'webp', 'mp3', 'wav', 'm4a')),
    CONSTRAINT files_name_check CHECK (char_length(original_name) BETWEEN 1 AND 255),
    CONSTRAINT files_size_check CHECK (size_bytes >= 1),
    CONSTRAINT files_sha256_check CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT files_scan_state_check CHECK (scan_state IN ('unscanned', 'clean', 'infected')),
    CONSTRAINT files_pages_check CHECK (pages IS NULL OR pages >= 1),
    CONSTRAINT files_duration_check CHECK (duration_ms IS NULL OR duration_ms >= 0),
    CONSTRAINT files_storage_key_key UNIQUE (storage_key),
    CONSTRAINT files_id_owner_key UNIQUE (id, owner_id)
);

CREATE INDEX files_owner_sha256_idx ON files (owner_id, sha256);

CREATE TABLE section_audio (
    section_version_id uuid NOT NULL,
    part integer NOT NULL,
    position integer NOT NULL,
    file_id uuid NOT NULL,
    duration_ms integer,
    CONSTRAINT section_audio_pkey PRIMARY KEY (section_version_id, part, position),
    CONSTRAINT section_audio_part_check CHECK (part BETWEEN 1 AND 4),
    CONSTRAINT section_audio_position_check CHECK (position >= 1),
    CONSTRAINT section_audio_duration_check CHECK (duration_ms IS NULL OR duration_ms >= 0),
    CONSTRAINT section_audio_version_fkey FOREIGN KEY (section_version_id)
        REFERENCES section_versions (id) ON DELETE CASCADE,
    CONSTRAINT section_audio_file_fkey FOREIGN KEY (file_id) REFERENCES files (id)
);

CREATE INDEX section_audio_file_idx ON section_audio (file_id);

-- Play instructions only: the original audio file is never changed.
CREATE TABLE audio_edits (
    id uuid PRIMARY KEY,
    section_version_id uuid NOT NULL,
    part integer NOT NULL,
    seq integer NOT NULL,
    kind text NOT NULL,
    start_ms integer,
    end_ms integer,
    at_ms integer,
    duration_ms integer,
    undone_at timestamptz,
    created_at timestamptz NOT NULL,
    CONSTRAINT audio_edits_part_check CHECK (part BETWEEN 1 AND 4),
    CONSTRAINT audio_edits_seq_check CHECK (seq >= 1),
    CONSTRAINT audio_edits_kind_check CHECK (kind IN ('cut', 'silence')),
    CONSTRAINT audio_edits_values_check CHECK (
        (kind = 'cut' AND start_ms IS NOT NULL AND end_ms IS NOT NULL
            AND start_ms >= 0 AND end_ms > start_ms AND at_ms IS NULL AND duration_ms IS NULL)
        OR (kind = 'silence' AND at_ms IS NOT NULL AND duration_ms IS NOT NULL
            AND at_ms >= 0 AND duration_ms >= 0 AND start_ms IS NULL AND end_ms IS NULL)
    ),
    CONSTRAINT audio_edits_version_fkey FOREIGN KEY (section_version_id)
        REFERENCES section_versions (id) ON DELETE CASCADE,
    CONSTRAINT audio_edits_seq_key UNIQUE (section_version_id, part, seq)
);

CREATE TABLE transcripts (
    id uuid PRIMARY KEY,
    section_version_id uuid NOT NULL,
    part integer NOT NULL,
    source text NOT NULL,
    revision integer NOT NULL DEFAULT 1,
    created_at timestamptz NOT NULL,
    CONSTRAINT transcripts_part_check CHECK (part BETWEEN 1 AND 4),
    CONSTRAINT transcripts_source_check CHECK (source IN ('book', 'stt', 'user')),
    CONSTRAINT transcripts_revision_check CHECK (revision >= 1),
    CONSTRAINT transcripts_version_fkey FOREIGN KEY (section_version_id)
        REFERENCES section_versions (id) ON DELETE CASCADE,
    CONSTRAINT transcripts_part_source_key UNIQUE (section_version_id, part, source)
);

CREATE TABLE transcript_sentences (
    transcript_id uuid NOT NULL,
    seq integer NOT NULL,
    text text NOT NULL,
    speaker text,
    start_ms integer,
    end_ms integer,
    underlined boolean NOT NULL DEFAULT false,
    words jsonb NOT NULL DEFAULT '[]'::jsonb,
    CONSTRAINT transcript_sentences_pkey PRIMARY KEY (transcript_id, seq),
    CONSTRAINT transcript_sentences_seq_check CHECK (seq >= 1),
    CONSTRAINT transcript_sentences_marks_check CHECK (
        (start_ms IS NULL AND end_ms IS NULL)
        OR (start_ms IS NOT NULL AND end_ms IS NOT NULL AND start_ms >= 0 AND start_ms < end_ms)
    ),
    CONSTRAINT transcript_sentences_words_check CHECK (jsonb_typeof(words) = 'array'),
    CONSTRAINT transcript_sentences_transcript_fkey FOREIGN KEY (transcript_id)
        REFERENCES transcripts (id) ON DELETE CASCADE
);

CREATE TABLE question_groups (
    id uuid PRIMARY KEY,
    section_version_id uuid NOT NULL,
    part integer NOT NULL,
    position integer NOT NULL,
    kind text NOT NULL,
    instruction text NOT NULL DEFAULT '',
    shared_text text,
    options jsonb,
    first_question integer NOT NULL,
    last_question integer NOT NULL,
    CONSTRAINT question_groups_part_check CHECK (part BETWEEN 1 AND 4),
    CONSTRAINT question_groups_position_check CHECK (position >= 1),
    CONSTRAINT question_groups_kind_check CHECK (kind ~ '^[a-z][a-z0-9_]{1,39}$'),
    CONSTRAINT question_groups_shared_text_check CHECK (shared_text IS NULL OR char_length(shared_text) <= 20000),
    CONSTRAINT question_groups_range_check CHECK (first_question >= 1 AND first_question <= last_question),
    CONSTRAINT question_groups_version_fkey FOREIGN KEY (section_version_id)
        REFERENCES section_versions (id) ON DELETE CASCADE,
    CONSTRAINT question_groups_position_key UNIQUE (section_version_id, position)
);

CREATE TABLE questions (
    id uuid PRIMARY KEY,
    lineage_id uuid NOT NULL,
    section_version_id uuid NOT NULL,
    group_id uuid NOT NULL,
    number integer NOT NULL,
    part integer NOT NULL,
    question_type text NOT NULL,
    prompt text NOT NULL,
    body jsonb NOT NULL DEFAULT '{}'::jsonb,
    word_limit_words integer,
    word_limit_numbers integer,
    flags text[] NOT NULL DEFAULT '{}',
    question_hash bytea NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT questions_number_check CHECK (number >= 1),
    CONSTRAINT questions_part_check CHECK (part BETWEEN 1 AND 4),
    CONSTRAINT questions_body_check CHECK (jsonb_typeof(body) = 'object' AND pg_column_size(body) <= 16384),
    CONSTRAINT questions_word_limit_check CHECK (
        (word_limit_words IS NULL AND word_limit_numbers IS NULL)
        OR (word_limit_words >= 0 AND word_limit_numbers >= 0)
    ),
    CONSTRAINT questions_hash_check CHECK (octet_length(question_hash) = 32),
    CONSTRAINT questions_version_fkey FOREIGN KEY (section_version_id)
        REFERENCES section_versions (id) ON DELETE CASCADE,
    CONSTRAINT questions_group_fkey FOREIGN KEY (group_id)
        REFERENCES question_groups (id) ON DELETE CASCADE,
    CONSTRAINT questions_number_key UNIQUE (section_version_id, number)
);

CREATE INDEX questions_group_idx ON questions (group_id);
CREATE INDEX questions_lineage_idx ON questions (lineage_id);

-- "IN EITHER ORDER": several questions share one set of accepted answers.
CREATE TABLE answer_groups (
    id uuid PRIMARY KEY,
    section_version_id uuid NOT NULL,
    questions integer[] NOT NULL,
    accepted_set jsonb NOT NULL,
    ordering text NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT answer_groups_questions_check CHECK (cardinality(questions) >= 2),
    CONSTRAINT answer_groups_accepted_check CHECK (jsonb_typeof(accepted_set) = 'array'),
    CONSTRAINT answer_groups_ordering_check CHECK (ordering IN ('any', 'fixed')),
    CONSTRAINT answer_groups_version_fkey FOREIGN KEY (section_version_id)
        REFERENCES section_versions (id) ON DELETE CASCADE
);

CREATE INDEX answer_groups_version_idx ON answer_groups (section_version_id);

-- Append-only history: an edit marks the old row superseded and adds a new one.
CREATE TABLE answers (
    id uuid PRIMARY KEY,
    question_id uuid NOT NULL,
    source text NOT NULL,
    accepted jsonb NOT NULL,
    note text,
    answer_group_id uuid,
    created_by uuid,
    created_at timestamptz NOT NULL,
    superseded_at timestamptz,
    CONSTRAINT answers_source_check CHECK (source IN ('original', 'ai', 'user')),
    CONSTRAINT answers_accepted_check CHECK (
        jsonb_typeof(accepted) = 'array' AND jsonb_array_length(accepted) BETWEEN 1 AND 20
    ),
    CONSTRAINT answers_note_check CHECK (note IS NULL OR char_length(note) <= 500),
    CONSTRAINT answers_question_fkey FOREIGN KEY (question_id) REFERENCES questions (id) ON DELETE CASCADE,
    CONSTRAINT answers_group_fkey FOREIGN KEY (answer_group_id) REFERENCES answer_groups (id) ON DELETE SET NULL
);

CREATE UNIQUE INDEX answers_current_key ON answers (question_id, source)
    WHERE superseded_at IS NULL;

CREATE TABLE question_evidence (
    question_id uuid PRIMARY KEY,
    text text NOT NULL,
    start_ms integer,
    end_ms integer,
    align_score real,
    page_number integer,
    bbox jsonb,
    sentence_seqs integer[] NOT NULL DEFAULT '{}',
    CONSTRAINT question_evidence_marks_check CHECK (
        (start_ms IS NULL AND end_ms IS NULL)
        OR (start_ms IS NOT NULL AND end_ms IS NOT NULL AND start_ms >= 0 AND start_ms < end_ms)
    ),
    CONSTRAINT question_evidence_score_check CHECK (align_score IS NULL OR (align_score >= 0 AND align_score <= 1)),
    CONSTRAINT question_evidence_page_check CHECK (page_number IS NULL OR page_number >= 1),
    CONSTRAINT question_evidence_bbox_check CHECK (bbox IS NULL OR (jsonb_typeof(bbox) = 'array' AND jsonb_array_length(bbox) = 4)),
    CONSTRAINT question_evidence_question_fkey FOREIGN KEY (question_id) REFERENCES questions (id) ON DELETE CASCADE
);
