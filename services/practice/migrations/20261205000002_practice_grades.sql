-- Band tables (data, versioned, one active per skill) and the grades of attempts (inserted
-- once, never changed).

CREATE TABLE band_table_versions (
    skill text NOT NULL,                    -- listening or reading
    version integer NOT NULL,               -- 1, 2, 3 ... per skill
    rows jsonb NOT NULL,                    -- [{band, min_raw, max_raw}], checked before it is stored
    note text NOT NULL,                     -- where the numbers come from
    created_at timestamptz NOT NULL,
    created_by uuid,                        -- the admin who made this version; null for the seed
    active boolean NOT NULL,                -- the version new grades use
    CONSTRAINT band_table_versions_pkey PRIMARY KEY (skill, version),
    CONSTRAINT band_table_versions_skill_check CHECK (skill IN ('listening', 'reading')),
    CONSTRAINT band_table_versions_version_check CHECK (version >= 1),
    CONSTRAINT band_table_versions_rows_check CHECK (jsonb_typeof(rows) = 'array')
);

-- One active version per skill.
CREATE UNIQUE INDEX band_table_versions_one_active_key ON band_table_versions (skill)
    WHERE active;

-- Version 1: the table of the exam-room requirements. Only the anchor points (Listening 16, 23,
-- 30, 35; Reading 15, 23, 30, 35) are published by ielts.org; the other rows are the commonly
-- used table. The result always says Estimate. Reading is stored and not used until slice 7.
INSERT INTO band_table_versions (skill, version, rows, note, created_at, created_by, active)
VALUES
    ('listening', 1,
     '[{"band":9.0,"min_raw":39,"max_raw":40},{"band":8.5,"min_raw":37,"max_raw":38},
       {"band":8.0,"min_raw":35,"max_raw":36},{"band":7.5,"min_raw":32,"max_raw":34},
       {"band":7.0,"min_raw":30,"max_raw":31},{"band":6.5,"min_raw":26,"max_raw":29},
       {"band":6.0,"min_raw":23,"max_raw":25},{"band":5.5,"min_raw":18,"max_raw":22},
       {"band":5.0,"min_raw":16,"max_raw":17},{"band":4.5,"min_raw":13,"max_raw":15},
       {"band":4.0,"min_raw":11,"max_raw":12}]'::jsonb,
     'anchors from ielts.org, other rows common table, real thresholds change per test',
     TIMESTAMPTZ '2026-11-27 00:00:00+00', NULL, true),
    ('reading', 1,
     '[{"band":9.0,"min_raw":39,"max_raw":40},{"band":8.5,"min_raw":37,"max_raw":38},
       {"band":8.0,"min_raw":35,"max_raw":36},{"band":7.5,"min_raw":33,"max_raw":34},
       {"band":7.0,"min_raw":30,"max_raw":32},{"band":6.5,"min_raw":27,"max_raw":29},
       {"band":6.0,"min_raw":23,"max_raw":26},{"band":5.5,"min_raw":19,"max_raw":22},
       {"band":5.0,"min_raw":15,"max_raw":18},{"band":4.5,"min_raw":13,"max_raw":14},
       {"band":4.0,"min_raw":10,"max_raw":12}]'::jsonb,
     'anchors from ielts.org, other rows common table, real thresholds change per test',
     TIMESTAMPTZ '2026-11-27 00:00:00+00', NULL, false);

CREATE TABLE attempt_grades (
    id uuid PRIMARY KEY,
    attempt_id uuid NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
    grade_version integer NOT NULL,         -- 1 now; a later grade is a new row, never an update
    raw integer NOT NULL,                   -- right answers
    max integer NOT NULL,                   -- questions that could be scored
    band numeric(2,1),                      -- the estimated band; null when there is none
    band_table_version integer,             -- the table version the band came from
    band_note text,                         -- BELOW_4 when the score is under the lowest row
    flags text[] NOT NULL DEFAULT '{}',
    items jsonb NOT NULL,                   -- one entry per question; holds answers and keys, never logged
    event_id uuid NOT NULL,                 -- id of the graded event, so a replay keeps it
    created_at timestamptz NOT NULL,
    CONSTRAINT attempt_grades_attempt_version_key UNIQUE (attempt_id, grade_version),
    CONSTRAINT attempt_grades_version_check CHECK (grade_version >= 1),
    CONSTRAINT attempt_grades_score_check CHECK (raw >= 0 AND max >= 0 AND raw <= max),
    CONSTRAINT attempt_grades_band_check CHECK (
        band IS NULL OR (band >= 0 AND band <= 9 AND band_table_version IS NOT NULL)
    ),
    CONSTRAINT attempt_grades_items_check CHECK (jsonb_typeof(items) = 'array')
);
