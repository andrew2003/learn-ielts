const MIB = 1024 * 1024;

export type FileClass = "pdf" | "audio" | "image" | "word";

/** Mirrors `services/content/src/domain/{limits,filetype}.rs`; "MB" there is read as MiB. */
export const SIZE_LIMITS_BYTES: Record<FileClass, number> = {
  pdf: 200 * MIB,
  audio: 150 * MIB,
  image: 20 * MIB,
  word: 50 * MIB,
};

export const EXTENSIONS: Record<FileClass, readonly string[]> = {
  pdf: ["pdf"],
  word: ["docx"],
  image: ["png", "jpg", "jpeg", "webp"],
  audio: ["mp3", "wav", "m4a"],
};

export const MAX_FILES_PER_IMPORT = 50;
export const MAX_PAGES = 400;
export const MAX_AUDIO_MINUTES = 60;
export const ACCEPT_ATTRIBUTE = ".pdf,.docx,.png,.jpg,.jpeg,.webp,.mp3,.wav,.m4a";
export const ACCEPTED_EXTENSIONS: readonly string[] = Object.values(EXTENSIONS).flat();

export function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot === -1 ? "" : name.slice(dot + 1).toLowerCase();
}

export function classOf(name: string): FileClass | null {
  const extension = extensionOf(name);
  for (const [kind, list] of Object.entries(EXTENSIONS) as [FileClass, readonly string[]][]) {
    if (list.includes(extension)) {
      return kind;
    }
  }
  return null;
}

export type Refusal =
  { reason: "type" } | { reason: "size"; size: number; limit: number } | { reason: "empty" };

/** Checked in the browser before anything is sent; the server stays the last word. */
export function checkFile(name: string, size: number): Refusal | null {
  const kind = classOf(name);
  if (kind === null) {
    return { reason: "type" };
  }
  if (size <= 0) {
    return { reason: "empty" };
  }
  const limit = SIZE_LIMITS_BYTES[kind];
  return size > limit ? { reason: "size", size, limit } : null;
}

export function formatBytes(bytes: number): string {
  if (bytes >= MIB) {
    const value = bytes / MIB;
    return `${Number.isInteger(value) ? String(value) : value.toFixed(1)} MiB`;
  }
  return `${String(Math.max(1, Math.round(bytes / 1024)))} KiB`;
}
