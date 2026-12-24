-- The history of a learner is read newest first by the time of submission.
CREATE INDEX attempts_user_submitted_idx ON attempts (user_id, submitted_at DESC, id DESC)
    WHERE submitted_at IS NOT NULL;
