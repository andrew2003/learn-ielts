-- "This learner has finished this section" (F02-R02, F03-R12): a small copy fed by the grading
-- events of practice, so the library can tell a done test from a new one without asking
-- practice. It holds no answer, no score and no band. There is no foreign key: a test that is
-- deleted later leaves its row behind.

CREATE TABLE section_done (
    user_id uuid NOT NULL,
    attempt_id uuid NOT NULL,
    section_id uuid NOT NULL,
    skill text NOT NULL,
    mode text NOT NULL,
    graded_at timestamptz NOT NULL,
    CONSTRAINT section_done_pkey PRIMARY KEY (attempt_id, section_id),
    CONSTRAINT section_done_skill_check CHECK (skill IN ('listening', 'reading', 'writing', 'speaking')),
    CONSTRAINT section_done_mode_check CHECK (mode IN ('exam', 'practice'))
);

CREATE INDEX section_done_user_section_idx ON section_done (user_id, section_id);
