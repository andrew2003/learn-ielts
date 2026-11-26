/** Only a path inside this app is allowed as a sign-in return target. */
export function safeNext(value: string | null | undefined): string {
  if (typeof value !== "string" || !value.startsWith("/") || value.includes("//")) {
    return "/";
  }
  for (const char of value) {
    const code = char.charCodeAt(0);
    if (code < 0x20 || code === 0x7f || char === "\\") {
      return "/";
    }
  }
  return value;
}
