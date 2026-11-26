export function flatten(dictionary: Record<string, unknown>, prefix = ""): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(dictionary)) {
    const path = prefix === "" ? key : `${prefix}.${key}`;
    if (typeof value === "string") {
      out[path] = value;
    } else if (typeof value === "object" && value !== null) {
      Object.assign(out, flatten(value as Record<string, unknown>, path));
    }
  }
  return out;
}

function placeholders(text: string): string {
  return Array.from(text.matchAll(/\{\{\s*([\w.]+)\s*\}\}/g), (m) => m[1] ?? "")
    .sort()
    .join(",");
}

/** Returns one sentence per problem; an empty list means the two languages agree. */
export function checkParity(
  name: string,
  vi: Record<string, unknown>,
  en: Record<string, unknown>,
): string[] {
  const a = flatten(vi);
  const b = flatten(en);
  const problems: string[] = [];
  for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) {
    const left = a[key];
    const right = b[key];
    if (left === undefined) {
      problems.push(`${name}: key "${key}" is missing in vi`);
    } else if (right === undefined) {
      problems.push(`${name}: key "${key}" is missing in en`);
    } else if (left.trim() === "" || right.trim() === "") {
      problems.push(`${name}: key "${key}" is empty`);
    } else if (placeholders(left) !== placeholders(right)) {
      problems.push(`${name}: key "${key}" has different placeholders`);
    }
  }
  return problems;
}
