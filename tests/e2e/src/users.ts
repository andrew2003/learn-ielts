import { randomBytes } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

import { BUDGET_FILE_VARIABLE } from "../global-setup";
import { CookieJar } from "./cookies";
import { readEnv } from "./env";
import { createClient } from "./http";
import type { GatewayClient } from "./http";
import { textField } from "./json";
import { realMailDeps, waitForCode } from "./mail";
import type { MailDeps } from "./mail";

/** The gateway lets one address ask 20 codes per hour; a whole run may use at most this many. */
export const CODE_BUDGET = 18;

export interface BudgetStore {
  read(): number;
  write(value: number): void;
}

const memoryStore = (): BudgetStore => {
  let asked = 0;
  return {
    read: () => asked,
    write: (value) => {
      asked = value;
    },
  };
};

function fileStore(path: string): BudgetStore {
  return {
    read: () => {
      try {
        return Number(readFileSync(path, "utf8")) || 0;
      } catch {
        return 0;
      }
    },
    write: (value) => {
      writeFileSync(path, String(value));
    },
  };
}

export class CodeBudget {
  constructor(
    private readonly limit: number,
    private readonly store: BudgetStore = memoryStore(),
  ) {}

  take(): void {
    const asked = this.store.read();
    if (asked >= this.limit) {
      throw new Error(
        `The code budget of ${String(this.limit)} codes per run is used up. ` +
          "Reuse a signed-in user instead of asking for another code.",
      );
    }
    this.store.write(asked + 1);
  }
}

const runBudget = (): CodeBudget => {
  const path = process.env[BUDGET_FILE_VARIABLE];
  return new CodeBudget(CODE_BUDGET, path === undefined ? undefined : fileStore(path));
};

const sharedBudget = runBudget();

export function uniqueEmail(label: string): string {
  return `e2e-${label}-${randomBytes(4).toString("hex")}@example.test`;
}

export interface SignedInUser {
  email: string;
  jar: CookieJar;
  client: GatewayClient;
  userId: string;
  sessionId: string;
  deviceId: string;
}

export const DEVICE_INFO = { name: "E2E client", platform: "web", app_version: "0.0.0" } as const;

export async function signIn(
  label: string,
  options: { budget?: CodeBudget; mail?: MailDeps; gatewayUrl?: string } = {},
): Promise<SignedInUser> {
  const env = readEnv();
  const client = createClient(options.gatewayUrl ?? env.gatewayUrl);
  const budget = options.budget ?? sharedBudget;
  const email = uniqueEmail(label);
  budget.take();
  const asked = await client.send("POST", "/api/v1/auth/otp", { body: { email, locale: "en" } });
  if (asked.status !== 202) {
    throw new Error(`Asking for a code answered ${String(asked.status)}: ${asked.text}`);
  }
  const code = await waitForCode(email, options.mail ?? realMailDeps(env.mailpitUrl));
  const jar = new CookieJar();
  const verified = await client.send("POST", "/api/v1/auth/otp/verify", {
    jar,
    body: { challenge_id: textField(asked.json, "challenge_id"), code, device: DEVICE_INFO },
  });
  if (verified.status !== 200) {
    throw new Error(`Signing in answered ${String(verified.status)}: ${verified.text}`);
  }
  const user = verified.json as { user: unknown };
  return {
    email,
    jar,
    client,
    userId: textField(user.user, "id"),
    sessionId: textField(verified.json, "session_id"),
    deviceId: textField(verified.json, "device_id"),
  };
}

const pool = new Map<string, Promise<SignedInUser>>();

/**
 * One user per `name` for all specs of a worker, so specs that only need some signed-in account
 * do not ask for a code each. Never sign such a user out.
 */
export function pooledUser(name: "first" | "second"): Promise<SignedInUser> {
  let user = pool.get(name);
  if (user === undefined) {
    user = signIn(name);
    pool.set(name, user);
  }
  return user;
}

/** Browser tests ask the code through the page; they use the same budget and the same mailbox. */
export function takeCode(): void {
  sharedBudget.take();
}

export const browserMail = (): MailDeps => realMailDeps(readEnv().mailpitUrl);
