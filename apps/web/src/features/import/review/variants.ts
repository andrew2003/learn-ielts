export const MAX_VARIANTS = 20;
export const MAX_VARIANT_LENGTH = 200;

export type VariantProblem =
  | { code: "NONE" }
  | { code: "TOO_MANY" }
  | { code: "EMPTY"; index: number }
  | { code: "TOO_LONG"; index: number }
  | { code: "DUPLICATE"; index: number };

const squash = (value: string) => value.trim().replace(/\s+/g, " ");

/** Same limits as the server: 1 to 20 variants of 1 to 200 characters, no duplicates. */
export function checkVariants(values: readonly string[]): VariantProblem | null {
  if (values.length === 0) {
    return { code: "NONE" };
  }
  if (values.length > MAX_VARIANTS) {
    return { code: "TOO_MANY" };
  }
  const seen = new Set<string>();
  for (const [index, value] of values.entries()) {
    const clean = value.trim();
    if (clean === "") {
      return { code: "EMPTY", index };
    }
    if (clean.length > MAX_VARIANT_LENGTH) {
      return { code: "TOO_LONG", index };
    }
    const folded = squash(value).toLowerCase();
    if (seen.has(folded)) {
      return { code: "DUPLICATE", index };
    }
    seen.add(folded);
  }
  return null;
}

export function cleanVariants(values: readonly string[]): string[] {
  return values.map((value) => value.trim());
}
