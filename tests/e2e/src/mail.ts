import { asRecord } from "./json";

const SIX_DIGITS = /(?<!\d)\d{6}(?!\d)/;
const DEFAULT_TIMEOUT_MS = 15_000;
const DEFAULT_POLL_MS = 250;

export interface MailDeps {
  mailpitUrl: string;
  fetchJson: (url: string) => Promise<unknown>;
  now: () => number;
  sleep: (milliseconds: number) => Promise<void>;
  timeoutMs?: number;
  pollMs?: number;
}

export const realMailDeps = (mailpitUrl: string): MailDeps => ({
  mailpitUrl,
  fetchJson: async (url) => (await fetch(url)).json() as Promise<unknown>,
  now: () => Date.now(),
  sleep: (milliseconds) =>
    new Promise((resolve) => {
      setTimeout(resolve, milliseconds);
    }),
});

function newestCode(answer: unknown): string | undefined {
  const messages = asRecord(answer, "the Mailpit answer")["messages"];
  if (!Array.isArray(messages)) {
    return undefined;
  }
  const newest: unknown = messages[0];
  if (newest === undefined) {
    return undefined;
  }
  const snippet = asRecord(newest, "a Mailpit message")["Snippet"];
  return typeof snippet === "string" ? SIX_DIGITS.exec(snippet)?.[0] : undefined;
}

/** The six-digit code in the newest mail to `email`; polls until the deadline of the injected clock. */
export async function waitForCode(email: string, deps: MailDeps): Promise<string> {
  const timeoutMs = deps.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  const pollMs = deps.pollMs ?? DEFAULT_POLL_MS;
  const deadline = deps.now() + timeoutMs;
  const url = `${deps.mailpitUrl}/api/v1/search?query=${encodeURIComponent(`to:${email}`)}`;
  for (;;) {
    const code = newestCode(await deps.fetchJson(url));
    if (code !== undefined) {
      return code;
    }
    if (deps.now() >= deadline) {
      throw new Error(`No sign-in mail reached ${email} within ${String(timeoutMs)} ms.`);
    }
    await deps.sleep(pollMs);
  }
}
