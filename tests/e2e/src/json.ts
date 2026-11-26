export function asRecord(value: unknown, what: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${what} is not a JSON object: ${JSON.stringify(value)}`);
  }
  return value as Record<string, unknown>;
}

export function textField(value: unknown, name: string): string {
  const found = asRecord(value, "the answer")[name];
  if (typeof found !== "string") {
    throw new Error(`The answer has no text field "${name}": ${JSON.stringify(value)}`);
  }
  return found;
}

export function listField(value: unknown, name: string): Record<string, unknown>[] {
  const found = asRecord(value, "the answer")[name];
  if (!Array.isArray(found)) {
    throw new Error(`The answer has no list "${name}": ${JSON.stringify(value)}`);
  }
  return found.map((item) => asRecord(item, `an item of "${name}"`));
}
