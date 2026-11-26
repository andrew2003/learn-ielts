-- The edits of a section draft, one row per applied operation, so the newest one can be undone.
-- `before` keeps what undo needs (the previous answer of the user, or the flags of the question);
-- it never holds an essay or a transcript.

CREATE TABLE section_edit_log (
    id uuid PRIMARY KEY,
    section_version_id uuid NOT NULL,
    seq integer NOT NULL,
    op_id uuid NOT NULL,
    kind text NOT NULL,
    target integer NOT NULL,
    before jsonb NOT NULL,
    after jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    undone_at timestamptz,
    CONSTRAINT section_edit_log_seq_check CHECK (seq >= 1),
    CONSTRAINT section_edit_log_kind_check CHECK (kind IN ('set_answer', 'clear_flag', 'set_audio_cut', 'insert_silence')),
    CONSTRAINT section_edit_log_target_check CHECK (target >= 1),
    CONSTRAINT section_edit_log_size_check CHECK (pg_column_size(before) + pg_column_size(after) <= 16384),
    CONSTRAINT section_edit_log_version_fkey FOREIGN KEY (section_version_id)
        REFERENCES section_versions (id) ON DELETE CASCADE,
    CONSTRAINT section_edit_log_op_key UNIQUE (section_version_id, op_id),
    CONSTRAINT section_edit_log_seq_key UNIQUE (section_version_id, seq)
);
