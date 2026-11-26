import { readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, test } from "vitest";

import { barItemsCollide } from "./bar-layout";

const box = (left: number, right: number) => ({ left, right });

test("t1_20_bar_collide_detects_overlap_between_neighbours", () => {
  expect(barItemsCollide([box(0, 72), box(72, 144), box(144, 216)])).toBe(false);
  expect(barItemsCollide([box(0, 80), box(72, 144)])).toBe(true);
  expect(barItemsCollide([box(0, 72), box(72, 144)])).toBe(false);
  expect(barItemsCollide([box(72, 144), box(0, 80)])).toBe(true);
  expect(barItemsCollide([])).toBe(false);
});

test("t1_20_bar_collide_ignores_sub_pixel_rounding", () => {
  expect(barItemsCollide([box(0, 72.4), box(72, 144)])).toBe(false);
});

test("t1_20_phone_bar_items_may_shrink_and_labels_may_break", () => {
  const css = readFileSync(join(__dirname, "shell.css"), "utf8");
  const phone = css.slice(css.indexOf("@media (width <= 768px)"));
  const rule = (selector: string) => {
    const start = phone.indexOf(`${selector} {`);
    expect(start).toBeGreaterThan(-1);
    return phone.slice(start, phone.indexOf("}", start));
  };
  expect(rule(".shell__bar li")).toContain("min-width: 0");
  expect(rule(".shell__bar .shell-link")).toContain("min-width: 0");
  expect(rule(".shell__bar .shell-link__label")).toContain("overflow-wrap: anywhere");
});
