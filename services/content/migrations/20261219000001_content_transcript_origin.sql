-- Where a sentence of a corrected transcript came from. A correction copies the best transcript
-- of a part to a `user` transcript; each sentence keeps the source it was copied from until the
-- owner edits or confirms it. NULL means the sentence belongs to its transcript's own source.

ALTER TABLE transcript_sentences ADD COLUMN origin text;
ALTER TABLE transcript_sentences ADD CONSTRAINT transcript_sentences_origin_check
    CHECK (origin IS NULL OR origin IN ('book', 'stt', 'user'));
