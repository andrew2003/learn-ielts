-- A dismissed suggestion is journaled like any other edit, so undo can show it again.

ALTER TABLE section_edit_log DROP CONSTRAINT section_edit_log_kind_check;
ALTER TABLE section_edit_log ADD CONSTRAINT section_edit_log_kind_check
    CHECK (kind IN ('set_answer', 'clear_flag', 'set_audio_cut', 'insert_silence', 'dismiss'));
