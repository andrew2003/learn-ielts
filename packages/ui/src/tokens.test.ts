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

const SETS = ["bw", "wb", "yb"] as const;
const roomSet = (name: (typeof SETS)[number]) =>
  colours(block(`:root[data-room-contrast="${name}"]`));

test("f02_r05_contrast_tokens_meet_the_ratios", () => {
  const all: [string, Record<string, string>][] = [
    ["light", light],
    ["dark", dark],
    ...SETS.map((name): [string, Record<string, string>] => [name, roomSet(name)]),
  ];
  for (const [name, theme] of all) {
    expect(theme["highlight"], `${name}: highlight exists`).toBeDefined();
    expect(
      ratio(theme["on-highlight"] ?? "", theme["highlight"] ?? ""),
      `${name}: on-highlight on highlight`,
    ).toBeGreaterThanOrEqual(4.5);
    expect(
      ratio(theme["on-primary"] ?? "", theme["primary"] ?? ""),
      `${name}: on-primary on primary`,
    ).toBeGreaterThanOrEqual(4.5);
    for (const tone of ["danger", "success", "warning"]) {
      expect(
        ratio(theme[tone] ?? "", theme["bg"] ?? ""),
        `${name}: ${tone} on bg`,
      ).toBeGreaterThanOrEqual(4.5);
    }
    expect(
      ratio(theme["focus"] ?? "", theme["bg"] ?? ""),
      `${name}: focus on bg`,
    ).toBeGreaterThanOrEqual(3);
  }
  for (const name of SETS) {
    const set = roomSet(name);
    for (const neighbour of ["bg", "surface"]) {
      expect(
        ratio(set["text"] ?? "", set[neighbour] ?? ""),
        `${name}: text on ${neighbour}`,
      ).toBeGreaterThanOrEqual(7);
      expect(
        ratio(set["text-muted"] ?? "", set[neighbour] ?? ""),
        `${name}: muted on ${neighbour}`,
      ).toBeGreaterThanOrEqual(7);
    }
  }
});

test("f02_r05_contrast_sets_come_after_the_dark_blocks_and_beat_them", () => {
  const darkMedia = css.indexOf(':root:not([data-theme="light"])');
  const darkSelector = css.indexOf('[data-theme="dark"] {');
  for (const name of SETS) {
    const at = css.indexOf(`:root[data-room-contrast="${name}"] {`);
    expect(at, `${name}: selector exists`).toBeGreaterThan(-1);
    expect(at, `${name}: after the machine dark block`).toBeGreaterThan(darkMedia);
    expect(at, `${name}: after the dark theme block`).toBeGreaterThan(darkSelector);
  }
  expect(Object.keys(roomSet("bw")).sort()).toEqual(Object.keys(roomSet("wb")).sort());
  expect(Object.keys(roomSet("bw")).sort()).toEqual(Object.keys(roomSet("yb")).sort());
});
