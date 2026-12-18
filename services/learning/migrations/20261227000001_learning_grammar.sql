-- The grammar map, versioned lessons, exercises and each learner's mastery. The map and the
-- lessons are shared content; only `grammar_mastery` and `grammar_review_results` belong to a
-- learner. Exercise rows hold answer keys and are read by the server only.

CREATE TABLE grammar_topics (
    code text PRIMARY KEY,
    level smallint NOT NULL,
    position integer NOT NULL UNIQUE,
    title_vi text NOT NULL,
    title_en text NOT NULL,
    error_codes text[] NOT NULL,
    prerequisites text[] NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT grammar_topics_code_check CHECK (code ~ '^GR-[1-4]-[0-9]{2}$'),
    CONSTRAINT grammar_topics_level_check
        CHECK (level BETWEEN 1 AND 4 AND level = substring(code from 4 for 1)::smallint),
    CONSTRAINT grammar_topics_title_vi_check
        CHECK (title_vi = btrim(title_vi) AND char_length(title_vi) BETWEEN 1 AND 120),
    CONSTRAINT grammar_topics_title_en_check
        CHECK (title_en = btrim(title_en) AND char_length(title_en) BETWEEN 1 AND 120),
    CONSTRAINT grammar_topics_error_codes_check
        CHECK (cardinality(error_codes) >= 1
            AND array_to_string(error_codes, ',') ~ '^([A-Z]{3}-[0-9]{2})(,[A-Z]{3}-[0-9]{2})*$'),
    CONSTRAINT grammar_topics_prerequisites_check
        CHECK (cardinality(prerequisites) = 0
            OR array_to_string(prerequisites, ',') ~ '^(GR-[1-4]-[0-9]{2})(,GR-[1-4]-[0-9]{2})*$')
);

CREATE TABLE grammar_lessons (
    topic_code text NOT NULL REFERENCES grammar_topics (code),
    version integer NOT NULL,
    state text NOT NULL DEFAULT 'draft',
    origin text NOT NULL,
    content jsonb NOT NULL,
    reviewer text,
    review_record jsonb,
    batch text,
    created_at timestamptz NOT NULL DEFAULT now(),
    checked_at timestamptz,
    published_at timestamptz,
    retired_at timestamptz,
    PRIMARY KEY (topic_code, version),
    CONSTRAINT grammar_lessons_version_check CHECK (version >= 1),
    CONSTRAINT grammar_lessons_state_check
        CHECK (state IN ('draft', 'checked', 'published', 'retired')),
    CONSTRAINT grammar_lessons_origin_check
        CHECK (origin IN ('ai_checked', 'ai_generated', 'teacher_reviewed')),
    CONSTRAINT grammar_lessons_content_check
        CHECK (jsonb_typeof(content) = 'object' AND octet_length(content::text) <= 65536),
    CONSTRAINT grammar_lessons_reviewer_check CHECK (char_length(reviewer) <= 120),
    CONSTRAINT grammar_lessons_record_check
        CHECK (review_record IS NULL
            OR (jsonb_typeof(review_record) = 'object'
                AND octet_length(review_record::text) <= 32768)),
    CONSTRAINT grammar_lessons_batch_check CHECK (char_length(batch) <= 60),
    CONSTRAINT grammar_lessons_checked_at_check
        CHECK (state NOT IN ('checked', 'published') OR checked_at IS NOT NULL),
    CONSTRAINT grammar_lessons_published_at_check
        CHECK (state <> 'published' OR published_at IS NOT NULL),
    CONSTRAINT grammar_lessons_retired_at_check
        CHECK (state <> 'retired' OR retired_at IS NOT NULL)
);

CREATE UNIQUE INDEX grammar_lessons_one_published_idx
    ON grammar_lessons (topic_code) WHERE state = 'published';

CREATE FUNCTION grammar_lessons_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    old_rank integer;
    new_rank integer;
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.state <> 'draft' THEN
            RAISE EXCEPTION 'a lesson version past draft is never deleted'
                USING ERRCODE = '23514';
        END IF;
        RETURN OLD;
    END IF;
    IF NEW.topic_code IS DISTINCT FROM OLD.topic_code
        OR NEW.version IS DISTINCT FROM OLD.version
        OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        RAISE EXCEPTION 'topic, version and creation time of a lesson never change'
            USING ERRCODE = '23514';
    END IF;
    IF OLD.state <> 'draft' AND NEW.content IS DISTINCT FROM OLD.content THEN
        RAISE EXCEPTION 'the content of a lesson version is frozen after draft'
            USING ERRCODE = '23514';
    END IF;
    old_rank := CASE OLD.state WHEN 'draft' THEN 0 WHEN 'checked' THEN 1
        WHEN 'published' THEN 2 ELSE 3 END;
    new_rank := CASE NEW.state WHEN 'draft' THEN 0 WHEN 'checked' THEN 1
        WHEN 'published' THEN 2 ELSE 3 END;
    IF new_rank < old_rank THEN
        RAISE EXCEPTION 'a lesson version never moves backwards'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER grammar_lessons_guard_update BEFORE UPDATE ON grammar_lessons
    FOR EACH ROW EXECUTE FUNCTION grammar_lessons_guard();
CREATE TRIGGER grammar_lessons_guard_delete BEFORE DELETE ON grammar_lessons
    FOR EACH ROW EXECUTE FUNCTION grammar_lessons_guard();

CREATE TABLE grammar_exercises (
    exercise_id uuid PRIMARY KEY,
    topic_code text NOT NULL REFERENCES grammar_topics (code),
    lesson_version integer,
    source_ref text,
    kind text NOT NULL,
    origin text NOT NULL,
    state text NOT NULL DEFAULT 'active',
    error_code text NOT NULL,
    content jsonb NOT NULL,
    content_hash text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (topic_code, lesson_version) REFERENCES grammar_lessons (topic_code, version),
    CONSTRAINT grammar_exercises_ref_check CHECK (char_length(source_ref) <= 40),
    CONSTRAINT grammar_exercises_kind_check CHECK (kind IN (
        'choose_answer', 'fill_blank', 'verb_form', 'fix_error',
        'reorder', 'combine', 'rewrite', 'own_sentence')),
    CONSTRAINT grammar_exercises_origin_check
        CHECK (origin IN ('ai_checked', 'ai_generated', 'teacher_reviewed')),
    CONSTRAINT grammar_exercises_state_check
        CHECK (state IN ('active', 'held', 'hidden', 'retired')),
    CONSTRAINT grammar_exercises_error_code_check CHECK (error_code ~ '^[A-Z]{3}-[0-9]{2}$'),
    CONSTRAINT grammar_exercises_content_check
        CHECK (jsonb_typeof(content) = 'object' AND octet_length(content::text) <= 16384),
    CONSTRAINT grammar_exercises_hash_check CHECK (content_hash ~ '^[0-9a-f]{64}$'),
    CONSTRAINT grammar_exercises_duplicate_key UNIQUE (topic_code, kind, content_hash),
    CONSTRAINT grammar_exercises_source_key UNIQUE (topic_code, lesson_version, source_ref)
);

CREATE INDEX grammar_exercises_topic_idx ON grammar_exercises (topic_code, state);

CREATE TABLE grammar_mastery (
    user_id uuid NOT NULL,
    topic_code text NOT NULL REFERENCES grammar_topics (code),
    level text NOT NULL,
    review_stage smallint NOT NULL DEFAULT 0,
    first_lesson_at timestamptz NOT NULL,
    level_changed_at timestamptz NOT NULL,
    next_review_at timestamptz,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, topic_code),
    CONSTRAINT grammar_mastery_level_check
        CHECK (level IN ('learning', 'good_at_exercises', 'usable')),
    CONSTRAINT grammar_mastery_stage_check CHECK (review_stage BETWEEN 0 AND 5)
);

CREATE INDEX grammar_mastery_due_idx
    ON grammar_mastery (user_id, next_review_at) WHERE next_review_at IS NOT NULL;

CREATE TABLE grammar_review_results (
    result_id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    topic_code text NOT NULL REFERENCES grammar_topics (code),
    study_day date NOT NULL,
    answered smallint NOT NULL,
    correct smallint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT grammar_review_results_answered_check CHECK (answered >= 1),
    CONSTRAINT grammar_review_results_correct_check CHECK (correct BETWEEN 0 AND answered)
);

CREATE INDEX grammar_review_results_recent_idx
    ON grammar_review_results (user_id, topic_code, created_at DESC);
