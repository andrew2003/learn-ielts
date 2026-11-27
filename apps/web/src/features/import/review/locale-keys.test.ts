import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

import { flatten } from "../../../i18n/parity";
import { LOCALE_FILES } from "../../../i18n/setup";

const SOURCES = readdirSync(__dirname)
  .filter((name) => name.endsWith(".tsx") && !name.endsWith(".test.tsx"))
  .map((name) => readFileSync(join(__dirname, name), "utf8"))
  .join("\n");

function isUsed(key: string): boolean {
  if (SOURCES.includes(`"${key}"`)) {
    return true;
  }
  const parts = key.split(".");
  for (let length = 1; length < parts.length; length += 1) {
    if (SOURCES.includes(`\`${parts.slice(0, length).join(".")}.\${`)) {
      return true;
    }
  }
  return false;
}

test("f01_r14_every_review_text_key_is_used_and_in_both_languages", () => {
  const files = LOCALE_FILES.filter((file) => file.namespace === "import-review");
  expect(files.map((file) => file.language).sort()).toEqual(["en", "vi"]);
  const [first, second] = files;
  const keys = Object.keys(flatten(first?.content ?? {})).sort();
  expect(keys.length).toBeGreaterThan(80);
  expect(Object.keys(flatten(second?.content ?? {})).sort()).toEqual(keys);
  expect(keys.filter((key) => !isUsed(key))).toEqual([]);
});
