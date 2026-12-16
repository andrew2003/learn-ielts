-- The open dictionaries, imported from local files. No learner data: an import replaces all the
-- rows of its source in one transaction.

CREATE TABLE dictionary_sources (
    source text PRIMARY KEY,
    imported_at timestamptz NOT NULL,
    entries bigint NOT NULL,
    skipped bigint NOT NULL,
    CONSTRAINT dictionary_sources_source_check
        CHECK (source IN ('enwiktionary', 'viwiktionary', 'cmudict', 'cefr-j', 'octanove'))
);

CREATE TABLE dictionary_entries (
    id uuid PRIMARY KEY,
    source text NOT NULL,
    headword text NOT NULL,
    headword_key text NOT NULL,
    pos text NOT NULL,
    ipa_uk text,
    ipa_us text,
    word_family text[] NOT NULL DEFAULT '{}',
    cefr text,
    CONSTRAINT dictionary_entries_source_check
        CHECK (source IN ('enwiktionary', 'viwiktionary', 'cmudict', 'cefr-j', 'octanove')),
    CONSTRAINT dictionary_entries_cefr_check
        CHECK (cefr IN ('A1', 'A2', 'B1', 'B2', 'C1', 'C2'))
);

CREATE INDEX dictionary_entries_key_idx ON dictionary_entries (headword_key);
CREATE INDEX dictionary_entries_source_idx ON dictionary_entries (source);

-- `id` is derived from the source, the word, the part of speech and the text, so a new import of
-- the same data keeps it.
CREATE TABLE dictionary_senses (
    id uuid PRIMARY KEY,
    entry_id uuid NOT NULL REFERENCES dictionary_entries (id) ON DELETE CASCADE,
    rank smallint NOT NULL,
    meaning_en text,
    meaning_vi text,
    examples text[] NOT NULL DEFAULT '{}',
    CONSTRAINT dictionary_senses_meaning_check
        CHECK (meaning_en IS NOT NULL OR meaning_vi IS NOT NULL)
);

CREATE INDEX dictionary_senses_entry_idx ON dictionary_senses (entry_id, rank);

-- `form` points an inflected form at its lemma, `alt` another spelling at the usual one.
CREATE TABLE dictionary_links (
    source text NOT NULL,
    from_key text NOT NULL,
    to_key text NOT NULL,
    kind text NOT NULL,
    PRIMARY KEY (from_key, to_key, kind, source),
    CONSTRAINT dictionary_links_kind_check CHECK (kind IN ('form', 'alt'))
);

CREATE INDEX dictionary_links_source_idx ON dictionary_links (source);

-- Vietnamese words of the meanings, for the search from Vietnamese. `vi_plain` has no marks.
CREATE TABLE dictionary_vi_terms (
    source text NOT NULL,
    vi_key text NOT NULL,
    vi_plain text NOT NULL,
    english_key text NOT NULL,
    PRIMARY KEY (vi_key, english_key, source)
);

CREATE INDEX dictionary_vi_terms_plain_idx ON dictionary_vi_terms (vi_plain);
CREATE INDEX dictionary_vi_terms_source_idx ON dictionary_vi_terms (source);
