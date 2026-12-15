-- A job result is read and applied once: `applied_at` says it was (or that it was dropped).
-- `rotation_unsure` marks a photographed page whose orientation could not be told, so the
-- preview can hint at it.

ALTER TABLE import_jobs ADD COLUMN applied_at timestamptz;
ALTER TABLE import_pages ADD COLUMN rotation_unsure boolean NOT NULL DEFAULT false;
