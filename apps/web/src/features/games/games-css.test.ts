import { readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, test } from "vitest";

test("f07_r04_a_long_synonym_never_overflows_its_button", () => {
  const css = readFileSync(join(__dirname, "games.css"), "utf8");
  const start = css.indexOf(".game-pairs__column .ui-button {");
  expect(start).toBeGreaterThan(-1);
  const rule = css.slice(start, css.indexOf("}", start));
  // A basis of zero lets the tap target's minimum height win over the text.
  expect(rule).toContain("flex: 1 0 auto");
});
