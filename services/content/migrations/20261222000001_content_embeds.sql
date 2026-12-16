-- A video that is only embedded (F01-R24): the id of a YouTube video for one Listening part.
-- Nothing is downloaded. A part with an embed and no audio file can be practised but never
-- taken as an exam.

CREATE TABLE section_embeds (
    section_version_id uuid NOT NULL,
    part integer NOT NULL,
    provider text NOT NULL,
    video_id text NOT NULL,
    CONSTRAINT section_embeds_pkey PRIMARY KEY (section_version_id, part),
    CONSTRAINT section_embeds_part_check CHECK (part BETWEEN 1 AND 4),
    CONSTRAINT section_embeds_provider_check CHECK (provider IN ('youtube')),
    CONSTRAINT section_embeds_video_check CHECK (video_id ~ '^[A-Za-z0-9_-]{11}$'),
    CONSTRAINT section_embeds_version_fkey FOREIGN KEY (section_version_id)
        REFERENCES section_versions (id) ON DELETE CASCADE
);

-- The part of the test the video of an import belongs to.
ALTER TABLE imports ADD COLUMN youtube_part integer NOT NULL DEFAULT 1;
ALTER TABLE imports ADD CONSTRAINT imports_youtube_part_check CHECK (youtube_part BETWEEN 1 AND 4);
