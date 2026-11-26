export interface E2eEnv {
  gatewayUrl: string;
  webUrl: string;
  mailpitUrl: string;
}

const NAMES = { gatewayUrl: "GATEWAY_URL", webUrl: "WEB_URL", mailpitUrl: "MAILPIT_URL" } as const;

export function readEnv(source: Record<string, string | undefined> = process.env): E2eEnv {
  const missing = Object.values(NAMES).filter((name) => (source[name] ?? "") === "");
  if (missing.length > 0) {
    throw new Error(
      `Missing environment variables: ${missing.join(", ")}. ` +
        "Run `python3 scripts/learn.py e2e`, or start the stack and export the values printed by `python3 scripts/learn.py env`.",
    );
  }
  return {
    gatewayUrl: source[NAMES.gatewayUrl] ?? "",
    webUrl: source[NAMES.webUrl] ?? "",
    mailpitUrl: source[NAMES.mailpitUrl] ?? "",
  };
}
