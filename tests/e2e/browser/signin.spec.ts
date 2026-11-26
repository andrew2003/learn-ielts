import { createClient } from "../src/http";
import { CookieJar } from "../src/cookies";
import { readEnv } from "../src/env";
import {
  accessCookieOf,
  askForCode,
  expect,
  expectOneDevice,
  finishSignIn,
  newEnglishContext,
  signInInBrowser,
  slowDownVerify,
  statusWithCookie,
  test,
  typeCode,
  wrongCodeFor,
} from "../src/browser";
import { account, apiErrors, auth } from "../src/ui-text";

const LOCK_AFTER = 5;

test("f10_r03_wrong_code_then_right_code_signs_in", async ({ page, watcher }) => {
  watcher.watch(page, [401, 422]);
  await page.goto("/");
  await expect(page).toHaveURL(/\/login/);

  const { email, code } = await askForCode(page, "wrong");
  await typeCode(page, wrongCodeFor(code));
  await expect(page.getByText(apiErrors.OTP_INVALID)).toBeVisible();
  await expect(page.getByText(email)).toBeVisible();
  await expect(page.getByLabel(auth.codeLabel, { exact: true })).toBeEditable();

  await finishSignIn(page, code);
  await page.goto("/account");
  await expect(page.getByText(email)).toBeVisible();
  await page.reload();
  await expect(page.getByText(email)).toBeVisible();
  await expectOneDevice(page);
});

test("f10_r03_five_wrong_codes_lock_the_right_one_too", async ({ page, context, watcher }) => {
  watcher.watch(page, [401, 422, 429]);
  await slowDownVerify(page);
  const { code, challengeId } = await askForCode(page, "lock");
  const wrong = wrongCodeFor(code);
  for (let attempt = 1; attempt < LOCK_AFTER; attempt += 1) {
    await typeCode(page, wrong);
    await expect(page.getByText(apiErrors.OTP_INVALID)).toBeVisible();
  }
  await typeCode(page, wrong);
  await expect(page.getByText(auth.locked)).toBeVisible();

  const device = { name: "E2E client", platform: "web", app_version: "0.0.0" };
  const jar = new CookieJar();
  const late = await createClient(readEnv().gatewayUrl).send("POST", "/api/v1/auth/otp/verify", {
    jar,
    body: { challenge_id: challengeId, code, device },
  });
  expect(late.status).toBe(429);
  expect(jar.header()).toBeUndefined();

  await expect(page).toHaveURL(/\/login/);
  expect((await context.cookies()).some((cookie) => cookie.name === "ielts_at")).toBe(false);
  await page.goto("/account");
  await expect(page).toHaveURL(/\/login/);
});

test("f10_r03_sign_out_in_the_browser_ends_the_old_cookie", async ({ page, context, watcher }) => {
  watcher.watch(page, [401]);
  await signInInBrowser(page, "out");
  const oldCookie = await accessCookieOf(context);
  expect(await statusWithCookie(oldCookie)).toBe(200);

  await page.getByRole("button", { name: account.signOut, exact: true }).click();
  await expect(page).toHaveURL(/\/login/);
  await expect
    .poll(() => statusWithCookie(oldCookie), { intervals: [250], timeout: 10_000 })
    .toBe(401);
  await page.goto("/account");
  await expect(page).toHaveURL(/\/login/);
});

test("f10_r03_two_users_in_two_browsers_see_only_themselves", async ({
  page,
  browser,
  watcher,
}) => {
  watcher.watch(page, [401]);
  const otherContext = await newEnglishContext(browser);
  try {
    const other = await otherContext.newPage();
    watcher.watch(other, [401]);
    const emailA = await signInInBrowser(page, "usera");
    const emailB = await signInInBrowser(other, "userb");

    await expect(page.getByText(emailA)).toBeVisible();
    await expect(page.getByText(emailB)).toHaveCount(0);
    await expect(other.getByText(emailB)).toBeVisible();
    await expect(other.getByText(emailA)).toHaveCount(0);
    await expectOneDevice(page);
    await expectOneDevice(other);

    await page.goto("/account");
    await page.getByRole("button", { name: account.signOut, exact: true }).click();
    await expect(page).toHaveURL(/\/login/);

    await other.goto("/account");
    await expect(other.getByText(emailB)).toBeVisible();
  } finally {
    await otherContext.close();
  }
});
