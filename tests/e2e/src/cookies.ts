function isCleared(attributes: Map<string, string>, now: number): boolean {
  const maxAge = attributes.get("max-age");
  if (maxAge !== undefined && Number(maxAge) <= 0) {
    return true;
  }
  const expires = attributes.get("expires");
  if (expires !== undefined) {
    const at = Date.parse(expires);
    return !Number.isNaN(at) && at <= now;
  }
  return false;
}

/** The cookies a browser would hold for one origin: no path or domain matching, only names and values. */
export class CookieJar {
  private readonly values = new Map<string, string>();

  store(setCookieHeaders: readonly string[]): void {
    for (const header of setCookieHeaders) {
      const [pair = "", ...rest] = header.split(";");
      const equals = pair.indexOf("=");
      if (equals <= 0) {
        continue;
      }
      const name = pair.slice(0, equals).trim();
      const value = pair.slice(equals + 1).trim();
      const attributes = new Map<string, string>();
      for (const part of rest) {
        const [key = "", ...tail] = part.split("=");
        attributes.set(key.trim().toLowerCase(), tail.join("=").trim());
      }
      if (isCleared(attributes, Date.now())) {
        this.values.delete(name);
      } else {
        this.values.set(name, value);
      }
    }
  }

  get(name: string): string | undefined {
    return this.values.get(name);
  }

  header(): string | undefined {
    if (this.values.size === 0) {
      return undefined;
    }
    return [...this.values].map(([name, value]) => `${name}=${value}`).join("; ");
  }

  clone(): CookieJar {
    const copy = new CookieJar();
    for (const [name, value] of this.values) {
      copy.values.set(name, value);
    }
    return copy;
  }
}
