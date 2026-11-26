import { expect, test } from "vitest";

import { checkParity } from "./parity";
import { LOCALE_FILES } from "./setup";

test("f10_r11_every_namespace_has_both_languages_with_the_same_keys", () => {
  const byNamespace = new Map<
    string,
    { vi?: Record<string, unknown>; en?: Record<string, unknown> }
  >();
  for (const file of LOCALE_FILES) {
    const entry = byNamespace.get(file.namespace) ?? {};
    entry[file.language] = file.content;
    byNamespace.set(file.namespace, entry);
  }
  expect(byNamespace.size).toBeGreaterThan(4);
  const problems: string[] = [];
  for (const [name, pair] of byNamespace) {
    if (pair.vi === undefined || pair.en === undefined) {
      problems.push(`${name}: one language file is missing`);
      continue;
    }
    problems.push(...checkParity(name, pair.vi, pair.en));
  }
  expect(problems).toEqual([]);
});

test("f10_r11_missing_translation_fails_the_suite", () => {
  expect(checkParity("fixture", { a: "x", b: { c: "y" } }, { a: "x" })).toEqual([
    'fixture: key "b.c" is missing in en',
  ]);
  expect(checkParity("fixture", { a: "x" }, { a: "x", extra: "z" })).toEqual([
    'fixture: key "extra" is missing in vi',
  ]);
  expect(checkParity("fixture", { a: "x" }, { a: "  " })).toEqual(['fixture: key "a" is empty']);
  expect(checkParity("fixture", { a: "Hi {{name}}" }, { a: "Hi {{user}}" })).toEqual([
    'fixture: key "a" has different placeholders',
  ]);
  expect(checkParity("fixture", { a: "Hi {{name}}" }, { a: "Ciao {{ name }}" })).toEqual([]);
});

test("f10_r11_every_language_file_has_the_two_languages_in_one_folder", () => {
  const folders = new Map<string, Set<string>>();
  for (const file of LOCALE_FILES) {
    const set = folders.get(file.path.replace(/\/(vi|en)\.json$/, "")) ?? new Set<string>();
    set.add(file.language);
    folders.set(file.path.replace(/\/(vi|en)\.json$/, ""), set);
  }
  for (const [folder, languages] of folders) {
    expect([folder, [...languages].sort()]).toEqual([folder, ["en", "vi"]]);
  }
});
