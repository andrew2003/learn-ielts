import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "vitest";

import { findColourLiterals, findHardCodedText } from "./test/source-scan";

const ROOTS = [resolve(process.cwd(), "src"), resolve(process.cwd(), "../../packages/ui/src")];

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? walk(path) : [path];
  });
}

const FILES = ROOTS.flatMap(walk);
const isTest = (path: string) => /\.test\.tsx?$/.test(path) || path.includes("/test/");

test("f10_r11_no_hard_coded_text_in_source", () => {
  const found: string[] = [];
  for (const path of FILES.filter((p) => p.endsWith(".tsx") && !isTest(p))) {
    for (const finding of findHardCodedText(readFileSync(path, "utf8"), path)) {
      found.push(`${path}:${String(finding.line)} ${finding.text}`);
    }
  }
  expect(found).toEqual([]);
});

test("f10_r11_the_scanner_reports_jsx_text_and_string_attributes", () => {
  const fixture = `export const A = () => <button aria-label="x" title={t("ok")}>Hello there</button>;`;
  const found = findHardCodedText(fixture);
  expect(found.map((f) => f.text)).toEqual(['aria-label="x"', "Hello there"]);
  expect(findHardCodedText(`export const B = () => <p>{t("a")} {name} 42 -</p>;`)).toEqual([]);
});

test("f13_r08_no_colour_literal_outside_tokens", () => {
  const found: string[] = [];
  for (const path of FILES.filter((p) => /\.(tsx?|css)$/.test(p) && !isTest(p))) {
    if (path.endsWith("tokens.css")) {
      continue;
    }
    for (const line of findColourLiterals(readFileSync(path, "utf8"))) {
      found.push(`${path}: ${line}`);
    }
  }
  expect(found).toEqual([]);
});

test("f13_r08_the_colour_scanner_reports_a_literal", () => {
  expect(findColourLiterals(".a { color: #fff; }")).toHaveLength(1);
  expect(findColourLiterals(".a { color: rgb(0 0 0 / 55%); }")).toHaveLength(1);
  expect(findColourLiterals(".a { color: var(--color-text); }")).toEqual([]);
});
