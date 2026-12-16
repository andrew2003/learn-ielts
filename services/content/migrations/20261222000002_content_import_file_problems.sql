-- A bad file is named on its own slot (F01-R09): which step could not read it, which part or
-- page, and how many files the slot has had. A slot whose second file is bad again is rejected:
-- it leaves the facts of the import and the good parts stay in the draft. No file name is
-- stored here.

ALTER TABLE import_files ADD COLUMN attempts integer NOT NULL DEFAULT 1;
ALTER TABLE import_files ADD COLUMN rejected_at timestamptz;
ALTER TABLE import_files ADD COLUMN problem_code text;
ALTER TABLE import_files ADD COLUMN problem_step text;
ALTER TABLE import_files ADD COLUMN problem_part integer;
ALTER TABLE import_files ADD COLUMN problem_page integer;
ALTER TABLE import_files ADD CONSTRAINT import_files_attempts_check CHECK (attempts >= 1);
ALTER TABLE import_files ADD CONSTRAINT import_files_problem_code_check
    CHECK (problem_code IS NULL OR char_length(problem_code) BETWEEN 1 AND 60);
ALTER TABLE import_files ADD CONSTRAINT import_files_problem_step_check
    CHECK (problem_step IS NULL OR problem_step IN ('checked', 'paged', 'transcribed'));
ALTER TABLE import_files ADD CONSTRAINT import_files_problem_part_check
    CHECK (problem_part IS NULL OR problem_part BETWEEN 1 AND 4);
ALTER TABLE import_files ADD CONSTRAINT import_files_problem_page_check
    CHECK (problem_page IS NULL OR problem_page >= 1);

-- The page a failed job says it could not read, when it says one.
ALTER TABLE import_jobs ADD COLUMN page integer;
ALTER TABLE import_job_events ADD COLUMN page integer;
ALTER TABLE import_jobs ADD CONSTRAINT import_jobs_page_check CHECK (page IS NULL OR page >= 1);
ALTER TABLE import_job_events ADD CONSTRAINT import_job_events_page_check CHECK (page IS NULL OR page >= 1);
