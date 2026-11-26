import axe from "axe-core";

/** Rules that need real layout or a whole page are off in the DOM emulator. */
const RULES_NEEDING_LAYOUT = [
  "color-contrast",
  "region",
  "landmark-one-main",
  "page-has-heading-one",
];

export async function violationsIn(container: Element): Promise<string[]> {
  const rules: Record<string, { enabled: boolean }> = {};
  for (const id of RULES_NEEDING_LAYOUT) {
    rules[id] = { enabled: false };
  }
  const result = await axe.run(container, { rules });
  return result.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`);
}
