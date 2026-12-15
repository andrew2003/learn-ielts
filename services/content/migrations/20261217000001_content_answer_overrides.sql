-- A person's own correction of an answer (F01-R08): one current `user` row per question and per
-- person, so two people can correct the same question of a shared test. The old index allowed
-- one current row per question and source. The new one is made first; then the old one goes.

CREATE UNIQUE INDEX answers_current_person_key ON answers (
    question_id,
    source,
    (COALESCE(created_by, '00000000-0000-0000-0000-000000000000'::uuid))
) WHERE superseded_at IS NULL;

DROP INDEX answers_current_key;
