import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";

const css = readFileSync(resolve(process.cwd(), "src/tokens.css"), "utf8");

function block(selector: string): string {
  const start = css.indexOf(`${selector} {`);
  if (start < 0) {
    throw new Error(`Selector not found: ${selector}`);
  }
  const open = css.indexOf("{", start);
  const close = css.indexOf("}", open);
  return css.slice(open + 1, close);
}

function colours(body: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const match of body.matchAll(/--color-([a-z-]+):\s*(#[0-9a-f]{6});/g)) {
    out[match[1] ?? ""] = match[2] ?? "";
  }
  return out;
}

function channel(value: number): number {
  const s = value / 255;
  return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
}

function luminance(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  return (
    0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255)
  );
}

export function ratio(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
}

const light = colours(block(":root"));
const dark = colours(block('[data-theme="dark"]'));
const darkFollowsMachine = colours(block(':root:not([data-theme="light"])'));

const TEXT_PAIRS: [string, string][] = [
  ["text", "bg"],
  ["text", "surface"],
  ["text-muted", "bg"],
  ["text-muted", "surface"],
  ["on-primary", "primary"],
  ["primary", "bg"],
  ["primary", "surface"],
  ["success", "bg"],
  ["success", "surface"],
  ["danger", "bg"],
  ["danger", "surface"],
  ["warning", "bg"],
  ["warning", "surface"],
  ["ai", "bg"],
  ["ai", "surface"],
];

test("f13_r08_tokens_contrast", () => {
  const measured: number[] = [];
  for (const [name, theme] of [
    ["light", light],
    ["dark", dark],
  ] as const) {
    for (const [fg, bg] of TEXT_PAIRS) {
      const value = ratio(theme[fg] ?? "", theme[bg] ?? "");
      measured.push(value);
      expect(value, `${name}: ${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5);
    }
    for (const neighbour of ["bg", "surface"]) {
      expect(
        ratio(theme.focus ?? "", theme[neighbour] ?? ""),
        `${name}: focus ring on ${neighbour}`,
      ).toBeGreaterThanOrEqual(3);
    }
    expect(ratio(theme.border ?? "", theme.bg ?? ""), `${name}: border`).toBeGreaterThanOrEqual(3);
  }
  console.info(`minimum text contrast: ${Math.min(...measured).toFixed(2)}:1`);
});

test("f13_r08_dark_set_is_the_same_in_both_selectors", () => {
  expect(darkFollowsMachine).toEqual(dark);
  expect(Object.keys(dark).sort()).toEqual(Object.keys(light).sort());
});

test("f13_r08_spacing_tokens_are_multiples_of_four_pixels", () => {
  for (const match of css.matchAll(/--space-\d+:\s*([0-9.]+)rem;/g)) {
    expect((Number(match[1]) * 16) % 4).toBe(0);
  }
});

test("f13_r08_contrast_of_new_pairs", () => {
  for (const [name, theme] of [
    ["light", light],
    ["dark", dark],
  ] as const) {
    expect(TEXT_PAIRS).toContainEqual(["on-primary", "primary"]);
    expect(
      ratio(theme["on-primary"] ?? "", theme.primary ?? ""),
      `${name}: selected switch text`,
    ).toBeGreaterThanOrEqual(4.5);
    for (const neighbour of ["bg", "surface"]) {
      expect(
        ratio(theme.primary ?? "", theme[neighbour] ?? ""),
        `${name}: selected switch outline on ${neighbour}`,
      ).toBeGreaterThanOrEqual(3);
    }
    expect(
      ratio(theme.border ?? "", theme.bg ?? ""),
      `${name}: group border`,
    ).toBeGreaterThanOrEqual(3);
  }
});
