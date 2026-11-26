import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const API_FOLDER = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "api");
const TEST_TITLE = /\btest(?:\.\w+)?\(\s*"([^"]+)"/g;

/** Titles of the tests in `tests/e2e/api/*.spec.ts`, found by reading the files (no stack needed). */
export function readApiTestTitles(folder: string = API_FOLDER): string[] {
  return readdirSync(folder)
    .filter((name) => name.endsWith(".spec.ts"))
    .flatMap((name) =>
      [...readFileSync(join(folder, name), "utf8").matchAll(TEST_TITLE)].map(
        (match) => match[1] ?? "",
      ),
    );
}
