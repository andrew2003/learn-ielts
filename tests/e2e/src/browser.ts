import { test as base, expect } from "@playwright/test";
import type { Browser, BrowserContext, Page, Response } from "@playwright/test";

import { CookieJar } from "./cookies";
import { readEnv } from "./env";
import type { AllowedFailure } from "./failures";
import { describeFailure, isAllowedFailure, problemCode } from "./failures";
import { createClient } from "./http";
import { waitForCode } from "./mail";
import { PREFERENCES_KEY, account, auth } from "./ui-text";
import { browserMail, takeCode, uniqueEmail } from "./users";

const DESKTOP_VIEWPORT = { width: 1440, height: 900 };
/** Chrome logs every failed request as a console error; the response listener judges those. */
const FAILED_REQUEST = /^Failed to load resource: the server responded with a status of \d{3}/;

export async function useEnglish(context: BrowserContext): Promise<void> {
  // The web app ships no favicon yet; Chrome asks for it and logs the 404 as a console error.
  await context.route("**/favicon.ico", (route) => route.fulfill({ status: 204 }));
  await context.addInitScript(
    ([key, value]) => {
      localStorage.setItem(key ?? "", value ?? "");
    },
    [PREFERENCES_KEY, JSON.stringify({ language: "en" })],
  );
}

/**
 * A second browser profile, for tests where two users are signed in at the same time. With
 * `cookiesOf` it starts with the cookies of another profile: the same user on a second device.
 */
export async function newEnglishContext(
  browser: Browser,
  cookiesOf?: BrowserContext,
): Promise<BrowserContext> {
  const cookies = cookiesOf === undefined ? undefined : await cookiesOf.cookies();
  const context = await browser.newContext({
    baseURL: readEnv().webUrl,
    viewport: DESKTOP_VIEWPORT,
    ...(cookies === undefined ? {} : { storageState: { cookies, origins: [] } }),
  });
  await useEnglish(context);
  return context;
}

export interface Watcher {
  /**
   * Records every console error, page error and failed response of the page, except a response
   * whose status, or status and problem code, is in `allowed`.
   */
  watch(page: Page, allowed: readonly AllowedFailure[]): void;
}

export const test = base.extend<{ watcher: Watcher }>({
  context: async ({ context }, use) => {
    await useEnglish(context);
    await use(context);
  },
  // eslint-disable-next-line no-empty-pattern -- Playwright reads a fixture's dependencies from this destructuring; this one has none.
  watcher: async ({}, use) => {
    const problems: string[] = [];
    const reading: Promise<void>[] = [];
    const judge = async (response: Response, allowed: readonly AllowedFailure[]) => {
      const body = await response.text().catch(() => "");
      const failure = {
        status: response.status(),
        method: response.request().method(),
        path: new URL(response.url()).pathname,
        code: problemCode(body),
      };
      if (!isAllowedFailure(failure, allowed)) {
        problems.push(describeFailure(failure));
      }
    };
    await use({
      watch(page, allowed) {
        page.on("console", (message) => {
          if (message.type() === "error" && !FAILED_REQUEST.test(message.text())) {
            problems.push(`console error: ${message.text()}`);
          }
        });
        page.on("pageerror", (error) => {
          problems.push(`page error: ${error.message}`);
        });
        page.on("response", (response) => {
          // A status allowed whatever its code needs no body: some bodies are never readable.
          if (response.status() >= 400 && !allowed.includes(response.status())) {
            reading.push(judge(response, allowed));
          }
        });
      },
    });
    await Promise.all(reading);
    expect(problems).toEqual([]);
  },
});

export { expect };

export interface AskedCode {
  email: string;
  code: string;
  challengeId: string;
}

/** Types an address (a fresh one unless given) on `/login`, sends it, and reads the code from the mailbox. */
export async function askForCode(
  page: Page,
  label: string,
  email: string = uniqueEmail(label),
): Promise<AskedCode> {
  await page.goto("/login");
  await page.getByLabel(auth.emailLabel, { exact: true }).fill(email);
  takeCode();
  const asked = page.waitForResponse(
    (response) =>
      response.url().endsWith("/api/v1/auth/otp") && response.request().method() === "POST",
  );
  await page.getByRole("button", { name: auth.sendCode, exact: true }).click();
  const answer = (await (await asked).json()) as { challenge_id: string };
  await expect(page.getByRole("button", { name: auth.changeEmail })).toBeVisible();
  await expect(page.getByText(email)).toBeVisible();
  const code = await waitForCode(email, browserMail());
  return { email, code, challengeId: answer.challenge_id };
}

/**
 * Types a code, presses verify and waits for the answer. The verify button drops a press while the
 * previous check is still running, so the next attempt waits until the button is no longer busy.
 */
export async function typeCode(page: Page, code: string): Promise<void> {
  const verify = page.getByRole("button", { name: auth.verify, exact: true });
  await expect(verify).not.toHaveAttribute("aria-busy", "true");
  await page.getByLabel(auth.codeLabel, { exact: true }).fill(code);
  const answered = page.waitForResponse(
    (response) =>
      response.url().endsWith("/api/v1/auth/otp/verify") && response.request().method() === "POST",
  );
  await verify.click();
  await answered;
}

const SLOW_VERIFY_MS = 700;

/** Holds every code check for a moment, as a slow server would, so a test cannot outrun the previous answer. */
export async function slowDownVerify(page: Page): Promise<void> {
  await page.route("**/api/v1/auth/otp/verify", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, SLOW_VERIFY_MS));
    await route.continue();
  });
}

/** The same code with its first digit changed: never right, and never a fixed guess that could be right. */
export function wrongCodeFor(code: string): string {
  const first = Number(code.charAt(0));
  return `${String((first + 1) % 10)}${code.slice(1)}`;
}

/** Types the right code and waits until the app has left `/login`, so the next step cannot cut the request short. */
export async function finishSignIn(page: Page, code: string): Promise<void> {
  await typeCode(page, code);
  await expect(page).not.toHaveURL(/\/login/);
}

export async function signInInBrowser(page: Page, label: string): Promise<string> {
  const { email, code } = await askForCode(page, label);
  await finishSignIn(page, code);
  await page.goto("/account");
  await expect(page.getByText(email)).toBeVisible();
  return email;
}

export async function expectOneDevice(page: Page): Promise<void> {
  await page.goto("/account/devices");
  const list = page.getByRole("list", { name: account.devices.listLabel });
  await expect(list.getByRole("listitem")).toHaveCount(1);
  await expect(list.getByText(account.devices.current, { exact: true })).toBeVisible();
}

export async function accessCookieOf(context: BrowserContext): Promise<string> {
  const found = (await context.cookies()).find((cookie) => cookie.name === "ielts_at");
  if (found === undefined) {
    throw new Error("The browser holds no ielts_at cookie.");
  }
  return found.value;
}

/** What the gateway answers to an access cookie value taken out of a browser. */
export async function statusWithCookie(value: string): Promise<number> {
  const jar = new CookieJar();
  jar.store([`ielts_at=${value}`]);
  return (await createClient(readEnv().gatewayUrl).send("GET", "/api/v1/me", { jar })).status;
}
