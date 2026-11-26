import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { runInThisContext } from "node:vm";
import { expect, test, vi } from "vitest";

import indexHtml from "../../index.html?raw";
import {
  PREFERENCES_KEY,
  initialLanguage,
  initialTheme,
  readPreferences,
  writePreferences,
} from "./preferences";

const fake = (value: string | null) => ({ getItem: () => value, setItem: () => undefined });
const throwing = {
  getItem: () => {
    throw new Error("blocked");
  },
  setItem: () => {
    throw new Error("full");
  },
};

test("f10_r13_preferences_read_survives_bad_storage", () => {
  for (const bad of ["not json", '{"theme":"pink"}', "[]", "null", '{"language":3}']) {
    expect(readPreferences(fake(bad))).toEqual({});
  }
  expect(readPreferences(throwing)).toEqual({});
  expect(readPreferences(null)).toEqual({});
  expect(() => {
    writePreferences(throwing, { theme: "dark" });
  }).not.toThrow();
  localStorage.setItem(PREFERENCES_KEY, '{"language":"en"}');
  writePreferences(localStorage, { theme: "dark" });
  expect(readPreferences(localStorage)).toEqual({ language: "en", theme: "dark" });
});

test("f10_r13_initial_language_order", () => {
  const stored = fake('{"language":"en"}');
  expect(initialLanguage(stored, "vi-VN")).toBe("en");
  expect(initialLanguage(fake(null), "en-GB")).toBe("en");
  expect(initialLanguage(fake(null), undefined)).toBe("vi");
  expect(initialTheme(fake('{"theme":"dark"}'))).toBe("dark");
  expect(initialTheme(fake(null))).toBe("system");
});

const script = readFileSync(resolve(process.cwd(), "public/prefs-init.js"), "utf8");

type Stored = string | null;

function runScript(stored: Stored, blocked = false) {
  document.documentElement.removeAttribute("data-theme");
  document.documentElement.lang = "en";
  localStorage.clear();
  if (stored !== null) {
    localStorage.setItem(PREFERENCES_KEY, stored);
  }
  const getter = vi.spyOn(window, "localStorage", "get");
  if (blocked) {
    getter.mockImplementation(() => {
      throw new Error("blocked");
    });
  }
  try {
    runInThisContext(script);
  } finally {
    getter.mockRestore();
  }
  return {
    theme: document.documentElement.getAttribute("data-theme"),
    lang: document.documentElement.lang,
  };
}

test("f10_r13_prefs_init_script_sets_theme_and_lang_before_react", () => {
  expect(runScript('{"language":"vi","theme":"dark"}')).toEqual({ theme: "dark", lang: "vi" });
  expect(runScript('{"theme":"light"}')).toEqual({ theme: "light", lang: "en" });
  for (const none of ['{"theme":"system"}', "{}", "garbage", null, '{"theme":"pink"}']) {
    expect(runScript(none)).toEqual({ theme: null, lang: "en" });
  }
  expect(runScript('{"theme":"dark"}', true)).toEqual({ theme: null, lang: "en" });
});

test("f10_r13_index_html_loads_prefs_init_first", () => {
  const page = new DOMParser().parseFromString(indexHtml, "text/html");
  const scripts = [...page.head.querySelectorAll("script")];
  const first = scripts[0];
  expect(first?.getAttribute("src")).toBe("/prefs-init.js");
  for (const attribute of ["type", "defer", "async"]) {
    expect(first?.hasAttribute(attribute)).toBe(false);
  }
  const all = [...page.querySelectorAll("script, link[rel='stylesheet']")];
  expect(all[0]).toBe(first);
  const module = page.querySelector("script[type='module']");
  expect(first?.compareDocumentPosition(module as Node) ?? 0).toBe(
    Node.DOCUMENT_POSITION_FOLLOWING,
  );
});
