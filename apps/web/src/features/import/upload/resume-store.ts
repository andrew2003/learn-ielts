export const RESUME_KEY = "learn-ielts:uploads:v1";
export const RESUME_MAX_AGE_MS = 24 * 60 * 60 * 1000;

interface Entry {
  upload_id: string;
  etags: Record<string, string>;
  saved_at: number;
}

export interface StoredUpload {
  uploadId: string;
  etags: Map<number, string>;
}

function readAll(storage: Storage, now: number): Record<string, Entry> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(storage.getItem(RESUME_KEY) ?? "{}");
  } catch {
    return {};
  }
  if (typeof parsed !== "object" || parsed === null) {
    return {};
  }
  const fresh: Record<string, Entry> = {};
  for (const [sha, value] of Object.entries(parsed as Record<string, unknown>)) {
    const entry = value as Partial<Entry> | null;
    if (
      entry !== null &&
      typeof entry.upload_id === "string" &&
      typeof entry.saved_at === "number" &&
      typeof entry.etags === "object" &&
      now - entry.saved_at <= RESUME_MAX_AGE_MS
    ) {
      fresh[sha] = { upload_id: entry.upload_id, etags: entry.etags, saved_at: entry.saved_at };
    }
  }
  return fresh;
}

function writeAll(storage: Storage, all: Record<string, Entry>): void {
  try {
    storage.setItem(RESUME_KEY, JSON.stringify(all));
  } catch {
    // A full or blocked store only means a reload sends every part again.
  }
}

/** Remembers the ETag of every stored part, by the file's sha256; no name, no content. */
export class ResumeStore {
  constructor(
    private readonly storage: Storage,
    private readonly now: () => number = Date.now,
  ) {}

  get(sha: string): StoredUpload | null {
    const entry = readAll(this.storage, this.now())[sha];
    if (entry === undefined) {
      return null;
    }
    return {
      uploadId: entry.upload_id,
      etags: new Map(Object.entries(entry.etags).map(([n, etag]) => [Number(n), etag])),
    };
  }

  save(sha: string, uploadId: string, etags: ReadonlyMap<number, string>): void {
    const all = readAll(this.storage, this.now());
    all[sha] = {
      upload_id: uploadId,
      etags: Object.fromEntries([...etags].map(([n, etag]) => [String(n), etag])),
      saved_at: this.now(),
    };
    writeAll(this.storage, all);
  }

  drop(sha: string): void {
    const all = readAll(this.storage, this.now());
    writeAll(this.storage, Object.fromEntries(Object.entries(all).filter(([key]) => key !== sha)));
  }
}
