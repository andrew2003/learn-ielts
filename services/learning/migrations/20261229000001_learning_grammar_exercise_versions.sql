-- A curated exercise belongs to one lesson version, so a version that keeps an exercise
-- unchanged gets its own row. Exercises made later (no version) stay unique among themselves.

ALTER TABLE grammar_exercises DROP CONSTRAINT grammar_exercises_duplicate_key;
ALTER TABLE grammar_exercises ADD CONSTRAINT grammar_exercises_duplicate_key
    UNIQUE NULLS NOT DISTINCT (topic_code, kind, content_hash, lesson_version);
