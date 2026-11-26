import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "vitest";

import { findMissingKeys, findUsedKeys } from "../test/key-scan";
import { flatten } from "./parity";
import { LOCALE_FILES } from "./setup";

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? walk(path) : [path];
  });
}

const defined: Record<string, Record<string, Record<string, string>>> = { vi: {}, en: {} };
for (const file of LOCALE_FILES) {
  const bucket = defined[file.language];
  if (bucket !== undefined) {
    bucket[file.namespace] = flatten(file.content);
  }
}

test("f10_r11_used_translation_keys_exist_in_both_languages", () => {
  const files = walk(resolve(process.cwd(), "src")).filter(
    (path) => path.endsWith(".tsx") && !/\.test\.tsx$/.test(path) && !path.includes("/test/"),
  );
  const missing: string[] = [];
  let checked = 0;
  for (const path of files) {
    const used = findUsedKeys(readFileSync(path, "utf8"));
    checked += used.length;
    missing.push(...findMissingKeys(used, defined).map((line) => `${path}: ${line}`));
  }
  expect(checked).toBeGreaterThan(50);
  expect(missing).toEqual([]);
});

test("f10_r11_the_key_scanner_reports_a_missing_key", () => {
  const source = `
    const { t } = useTranslation("account");
    t("devices.title"); t("nope.never"); t(\`dynamic.\${x}\`); t("states.retry", { ns: "app" }); t("app:skip"); t("app:nothing");
  `;
  const used = findUsedKeys(source);
  expect(used).toEqual([
    { namespace: "account", key: "devices.title" },
    { namespace: "account", key: "nope.never" },
    { namespace: "app", key: "states.retry" },
    { namespace: "app", key: "skip" },
    { namespace: "app", key: "nothing" },
  ]);
  const fake = {
    vi: { account: { "devices.title": "a" }, app: { skip: "b", "states.retry": "c" } },
    en: { account: { "devices.title": "a" }, app: { skip: "b", "states.retry": "c" } },
  };
  expect(findMissingKeys(used, fake)).toEqual([
    "account:nope.never is missing in vi",
    "account:nope.never is missing in en",
    "app:nothing is missing in vi",
    "app:nothing is missing in en",
  ]);
});
