-- Translations of the sentences of a learner's own recordings, made for that learner. `body` is a
-- translation of text the learner may read: it is never logged and never put in an event. The key
-- holds the hash of the sentence text it was made from, so an edited sentence has no translation
-- until it is made again. Every query filters on `user_id`; erasing a learner deletes by it.
CREATE TABLE sentence_translations (
    user_id uuid NOT NULL,
    sentence_id uuid NOT NULL,
    lang text NOT NULL,
    text_hash bytea NOT NULL,
    body text NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, sentence_id, lang, text_hash),
    CONSTRAINT sentence_translations_lang_check CHECK (lang IN ('vi', 'en')),
    CONSTRAINT sentence_translations_hash_check CHECK (length(text_hash) = 32),
    CONSTRAINT sentence_translations_body_check CHECK (char_length(body) BETWEEN 1 AND 1000)
);
