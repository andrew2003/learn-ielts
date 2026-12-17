import type { CardImportRequest, CardImportRow } from "../../api/vocabulary";

export const MAX_TEXT_CHARS = 300_000;
export const MAX_BASE64_CHARS = 900_000;
/** A meaning cut by the server is this long or a little under: it trims after cutting. */
const CUT_MEANING_CHARS = 490;

export interface ImportRow {
  /** The row number of the latest preview, as the commit names it. */
  n: number;
  word: string;
  meaning: string;
  status: CardImportRow["status"];
  code: string | null;
  include: boolean;
  edited: boolean;
  /** The cells that still hold the server's cut copy of a too long text. */
  cut: { word: boolean; meaning: boolean };
}

/** Only the first fault of a row is named, so a long word can hide a cut meaning. */
const cutCells = (row: CardImportRow): ImportRow["cut"] => ({
  word: row.code === "WORD_TOO_LONG",
  meaning:
    row.code === "MEANING_TOO_LONG" ||
    (row.code === "WORD_TOO_LONG" && Array.from(row.meaning_vi ?? "").length >= CUT_MEANING_CHARS),
});

export const fromPreview = (row: CardImportRow): ImportRow => ({
  n: row.n,
  word: row.headword ?? "",
  meaning: row.meaning_vi ?? "",
  status: row.status,
  code: row.code,
  include: row.status !== "error",
  edited: false,
  cut: cutCells(row),
});

/** Rows worth sending: both cells empty is no row. */
export const filled = (rows: readonly ImportRow[]): ImportRow[] =>
  rows.filter((row) => row.word.trim() !== "" || row.meaning.trim() !== "");

const quoted = (text: string): string => `"${text.replaceAll('"', '""')}"`;

/** The header line keeps a first word such as "term" from being read as one. */
export const toCsv = (rows: readonly ImportRow[]): string =>
  ["word,meaning", ...rows.map((row) => `${quoted(row.word)},${quoted(row.meaning)}`), ""].join(
    "\n",
  );

/**
 * The new preview of the rows that were sent, keeping the learner's text and choices. A row with a
 * cut cell stays a problem until that cell is edited: the server would now accept the cut copy.
 * Any other problem row stays one until the row is edited.
 */
export function rechecked(
  sent: readonly ImportRow[],
  preview: readonly CardImportRow[],
): ImportRow[] {
  return sent.map((row, index) => {
    const found = preview[index];
    if (found === undefined) {
      return row;
    }
    const stillCut = row.cut.word ? "WORD_TOO_LONG" : row.cut.meaning ? "MEANING_TOO_LONG" : null;
    if (stillCut !== null) {
      // A fault the server still finds is in what the learner typed, so it is named first.
      const code = found.status === "error" ? found.code : stillCut;
      return { ...row, n: found.n, status: "error", code, include: false, edited: false };
    }
    if (row.status === "error" && !row.edited) {
      return { ...row, n: found.n, include: false };
    }
    const include = found.status !== "error" && (row.status === "error" || row.include);
    return { ...row, n: found.n, status: found.status, code: found.code, include, edited: false };
  });
}

export type Source = { request: CardImportRequest } | { problem: "tooLarge" | "empty" | "badFile" };

export function fromText(kind: "paste" | "csv", text: string): Source {
  if (text.trim() === "") {
    return { problem: "empty" };
  }
  return Array.from(text).length > MAX_TEXT_CHARS
    ? { problem: "tooLarge" }
    : { request: { kind, text } };
}

export async function fromFile(file: File): Promise<Source> {
  const workbook = file.name.toLowerCase().endsWith(".xlsx");
  const bytes = workbook ? Math.ceil(file.size / 3) * 4 : file.size;
  // A text of this many bytes is over the limit whatever its characters are.
  if (bytes > (workbook ? MAX_BASE64_CHARS : MAX_TEXT_CHARS * 4)) {
    return { problem: "tooLarge" };
  }
  try {
    const content = new Uint8Array(await file.arrayBuffer());
    if (!workbook) {
      return fromText("csv", new TextDecoder("utf-8", { fatal: true }).decode(content));
    }
    let binary = "";
    for (const byte of content) {
      binary += String.fromCharCode(byte);
    }
    return { request: { kind: "xlsx", data_base64: btoa(binary) } };
  } catch {
    return { problem: "badFile" };
  }
}
