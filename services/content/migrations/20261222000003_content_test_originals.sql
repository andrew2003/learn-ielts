-- The Reading, Writing and Speaking pages of a whole-exam file, kept with the completed test
-- so nothing has to be uploaded again when those skills launch (F01-R04). No section exists
-- for them. The files of these rows are in use for as long as the test exists; the rows go with
-- the test.

CREATE TABLE test_originals (
    test_id uuid NOT NULL,
    skill text NOT NULL,
    position integer NOT NULL,
    file_id uuid NOT NULL,
    pdf_page integer NOT NULL,
    printed_number text,
    CONSTRAINT test_originals_pkey PRIMARY KEY (test_id, skill, position),
    CONSTRAINT test_originals_skill_check CHECK (skill IN ('reading', 'writing', 'speaking')),
    CONSTRAINT test_originals_position_check CHECK (position >= 1),
    CONSTRAINT test_originals_page_check CHECK (pdf_page >= 1),
    CONSTRAINT test_originals_test_fkey FOREIGN KEY (test_id) REFERENCES tests (id) ON DELETE CASCADE,
    CONSTRAINT test_originals_file_fkey FOREIGN KEY (file_id) REFERENCES files (id)
);

CREATE INDEX test_originals_file_idx ON test_originals (file_id);

-- A page of a whole-exam file may be a Reading, Writing or Speaking page.
ALTER TABLE import_pages DROP CONSTRAINT import_pages_role_check;
ALTER TABLE import_pages ADD CONSTRAINT import_pages_role_check CHECK (
    role IS NULL OR role IN ('cover', 'insert', 'listening_questions', 'listening_answers',
                             'listening_transcript', 'reading', 'writing', 'speaking', 'other')
);
