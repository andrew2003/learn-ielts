import type { BrowserContext, Page } from "@playwright/test";

import { askForCode, expect, finishSignIn, newEnglishContext, test } from "../src/browser";
import { AFTER_OWN_SUBMIT, DIAGNOSIS_QUEUE_PENDING } from "../src/failures";
import type { AllowedFailure } from "../src/failures";
import { asRecord, listField, textField } from "../src/json";
import { submitExam } from "../src/room";
import { seedFixtureTest } from "../src/seed";
import { guided, home, onboarding, plan, settings } from "../src/ui-text";

const RUN_TIMEOUT_MS = 4 * 60_000;
const GRADING_MS = 60_000;

const ALLOWED: readonly AllowedFailure[] = [
  401,
  AFTER_OWN_SUBMIT,
  ...DIAGNOSIS_QUEUE_PENDING,
  { status: 404, code: "NO_CONTENT", method: "POST", path: /\/guided-sessions$/ },
  { status: 404, code: "NOT_FOUND", method: "GET", path: /\/guided-sessions\/[^/]+$/ },
];

test.describe.configure({ mode: "serial" });

let learner: BrowserContext;
let other: BrowserContext;
let lessonUrl = "";

test.beforeAll(async ({ browser }) => {
  learner = await newEnglishContext(browser);
  other = await newEnglishContext(browser);
});

test.afterAll(async () => {
  await learner.close();
  await other.close();
});

async function signIn(page: Page, label: string): Promise<string> {
  const { code } = await askForCode(page, label);
  await finishSignIn(page, code);
  const reply = await page.request.get("/api/v1/me");
  return textField(asRecord(await reply.json(), "me"), "id");
}

async function todaysItems(page: Page) {
  const reply = await page.request.get("/api/v1/daily-session");
  expect(reply.status()).toBe(200);
  return listField(asRecord(await reply.json(), "daily session"), "items");
}

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const stepHeading = (page: Page, name: string) =>
  page.getByRole("heading", { level: 2, name, exact: true });
const rows = (page: Page) => page.getByRole("main").locator("li", { has: page.locator("h3") });
const todayTitle = (page: Page) =>
  page.getByRole("heading", { name: home.today.title, exact: true });

/**
 * Tabs through the sentence tool on a phone: no focused sentence may end up wholly behind the
 * tool's own panel, or under the study bar.
 */
async function walkTheSentences(page: Page): Promise<void> {
  const desktop = page.viewportSize();
  await page.setViewportSize({ width: 360, height: 740 });
  await expect(page.locator(".tool-sentence").first()).toBeVisible();
  const bar = page.getByRole("region", { name: home.bar.label });
  // The name of the task wraps instead of being cut off.
  await expect(bar.locator(".run-bar__text")).toHaveCSS("white-space", "normal");
  const hidden: string[] = [];
  let walked = 0;
  for (let press = 0; press < 40; press += 1) {
    await page.keyboard.press("Tab");
    const seen = await page.evaluate(() => {
      const focused = document.activeElement;
      if (!(focused instanceof HTMLElement) || focused.closest(".tool-list") === null) {
        return null;
      }
      const box = focused.getBoundingClientRect();
      const panel = document.querySelector(".tool-panel")?.getBoundingClientRect();
      const at = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      const behindPanel = panel !== undefined && box.top >= panel.top && box.bottom <= panel.bottom;
      const underBar = at?.closest(".run-bar") != null;
      return { covered: behindPanel || underBar, text: focused.textContent };
    });
    if (seen !== null) {
      walked += 1;
      if (seen.covered) {
        hidden.push(seen.text);
      }
    }
  }
  expect(walked).toBeGreaterThan(10);
  expect(hidden).toEqual([]);
  if (desktop !== null) {
    await page.setViewportSize(desktop);
  }
}

/** Adds a task of one kind through the dialog. */
async function addTask(page: Page, kind: keyof typeof home.kind): Promise<void> {
  await button(page, home.edit.add).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel(home.edit.kind).selectOption(kind);
  await button(page, home.edit.confirmAdd).click();
  await expect(dialog).toHaveCount(0);
  await expect(todayTitle(page)).toBeFocused();
}

/** The second change is made while the first one is still on its way to the server. */
async function changeMinutesAndSessionsQuickly(page: Page): Promise<void> {
  const url = "**/api/v1/study-plan";
  await page.goto("/settings");
  const minutes = page.getByLabel(settings.fields.minutes_per_day, { exact: true });
  const sessions = page.getByLabel(settings.fields.days_per_week, { exact: true });
  await expect(minutes).toHaveValue("45");
  let release = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route(url, async (route) => {
    if (route.request().method() === "PUT") {
      await held;
    }
    await route.continue();
  });
  await minutes.selectOption("60");
  await sessions.focus();
  await sessions.selectOption("7");
  await expect(minutes).toHaveValue("60");
  release();
  await expect
    .poll(async () => {
      const reply = await page.request.get("/api/v1/study-plan");
      const saved = asRecord(await reply.json(), "study plan");
      return [saved["minutes"], saved["sessions_per_week"]];
    })
    .toEqual([60, 7]);
  await expect(page.getByText(settings.saved, { exact: true })).toBeVisible();
  await expect(sessions).toBeFocused();
  await page.unroute(url);
  await page.reload();
  await expect(minutes).toHaveValue("60");
  await expect(sessions).toHaveValue("7");
}

test("f10_r12_first_run_plan_and_a_run_that_is_paused_and_continued", async ({ watcher }) => {
  test.setTimeout(RUN_TIMEOUT_MS);
  const page = await learner.newPage();
  watcher.watch(page, ALLOWED);
  const sessionReads: string[] = [];
  page.on("request", (request) => {
    if (new URL(request.url()).pathname === "/api/v1/daily-session") {
      sessionReads.push(request.method());
    }
  });
  const userId = await signIn(page, "slice4-home");
  // Signing in lands on Home, which sends a new learner to the first run.
  await expect(
    page.getByRole("heading", { name: onboarding.steps["1"].title, exact: true }),
  ).toBeVisible();
  // The day's session is not built before the learner has said how long they study.
  expect(sessionReads).toEqual([]);
  await seedFixtureTest(userId);
  await button(page, onboarding.skipAll).click();
  await expect(page.getByLabel(plan.minutes)).toBeVisible();
  await page.getByLabel(plan.minutes).fill("45");
  await button(page, plan.save).click();
  await expect(page.getByText(plan.saved, { exact: true })).toBeVisible();
  await page.reload();
  await expect(page.getByLabel(plan.minutes)).toHaveValue("45");

  await page.getByRole("link", { name: onboarding.final.start, exact: true }).click();
  await expect(page.getByRole("heading", { name: home.today.title, exact: true })).toBeVisible();
  await expect(rows(page).first()).toBeVisible();
  const items = await todaysItems(page);
  expect(items.length).toBeGreaterThan(0);
  await expect(rows(page)).toHaveCount(items.length);
  await expect(rows(page).first().locator("p").nth(1)).not.toBeEmpty();

  await button(page, home.today.start).click();
  await expect(page).not.toHaveURL(/\/$/);
  const opened = new URL(page.url()).pathname;
  await page
    .getByRole("navigation", { name: "Main menu" })
    .getByRole("link", { name: "Library" })
    .click();
  const bar = page.getByRole("region", { name: home.bar.label });
  await bar.getByRole("button", { name: home.bar.pause, exact: true }).click();
  await expect(page.getByRole("heading", { name: home.today.title, exact: true })).toBeVisible();
  await page.reload();
  await button(page, home.today.continue).click();
  await expect(page).toHaveURL(new RegExp(`${opened}$`));
  await changeMinutesAndSessionsQuickly(page);
});

test("f03_r01_a_guided_lesson_from_key_words_to_finish", async ({ watcher }) => {
  test.setTimeout(RUN_TIMEOUT_MS);
  const page = await learner.newPage();
  watcher.watch(page, ALLOWED);
  await page.goto("/");
  await expect(rows(page).first()).toBeVisible();
  if (!(await todaysItems(page)).some((item) => item["kind"] === "listening_guided")) {
    await addTask(page, "listening_guided");
  }
  const row = rows(page).filter({
    has: page.getByRole("heading", { name: home.kind.listening_guided, exact: true }),
  });
  await row.getByRole("button", { name: home.edit.change, exact: true }).click();
  const up = row.getByRole("button", { name: home.edit.moveUp, exact: true });
  while (await up.isEnabled()) {
    const before = await rows(page).locator("h3").allTextContents();
    await up.click();
    await expect.poll(() => rows(page).locator("h3").allTextContents()).not.toEqual(before);
    await expect(row.getByRole("button", { name: home.edit.change, exact: true })).toBeFocused();
  }
  // The paused item of the first run stays current until it is removed.
  for (const paused of await rows(page).filter({ hasText: home.state.paused }).all()) {
    await paused.getByRole("button", { name: home.edit.change, exact: true }).click();
    await paused.getByRole("button", { name: home.edit.remove, exact: true }).click();
    await expect(paused).toHaveCount(0);
    await expect(todayTitle(page)).toBeFocused();
  }
  await page.getByRole("button", { name: /^(Start|Continue)$/ }).click();

  await expect(stepHeading(page, guided.step.keywords)).toBeVisible();
  await expect(page).toHaveURL(/\/listening\/guided\?session=/);
  lessonUrl = page.url();
  await button(page, guided.next).click();

  await expect(stepHeading(page, guided.step.listen)).toBeVisible();
  await button(page, guided.listen.start).click();
  await expect(page).toHaveURL(/\/practice\//);
  await submitExam(page);
  await expect(page).toHaveURL(/\/attempts\/[^/]+\/result$/, { timeout: GRADING_MS });

  const back = page.getByRole("link", { name: home.bar.guided, exact: true });
  await back.click();
  await expect(stepHeading(page, guided.step.listen)).toBeVisible();
  await page.reload();
  await expect(stepHeading(page, guided.step.listen)).toBeVisible();
  await expect(button(page, guided.next)).toBeVisible({ timeout: GRADING_MS });
  await button(page, guided.next).click();

  await expect(stepHeading(page, guided.step.diagnose)).toBeVisible();
  await page.reload();
  await expect(stepHeading(page, guided.step.diagnose)).toBeVisible();
  await button(page, guided.next).click();
  await expect(stepHeading(page, guided.step.fix)).toBeVisible();
  await page.getByRole("link", { name: guided.fix.sentences, exact: true }).click();
  await walkTheSentences(page);
  await back.click();
  await expect(stepHeading(page, guided.step.fix)).toBeVisible();
  await button(page, guided.next).click();
  await expect(stepHeading(page, guided.step.wrap_up)).toBeVisible();
  await button(page, guided.wrap.finish).click();
  await expect(
    page.getByRole("heading", { name: guided.finished.title, exact: true }),
  ).toBeFocused();

  await expect
    .poll(async () => {
      const found = (await todaysItems(page)).find((item) => item["kind"] === "listening_guided");
      return found?.["state"];
    })
    .toBe("done");
});

test("f03_r01_a_learner_without_a_test_is_asked_to_upload", async ({ watcher }) => {
  const page = await other.newPage();
  watcher.watch(page, ALLOWED);
  await signIn(page, "slice4-empty");
  await page.goto("/listening/guided");
  await expect(page.getByText(guided.noContent.message, { exact: true })).toBeVisible();
  await button(page, guided.noContent.upload).click();
  await expect(page).toHaveURL(/\/import$/);
});

test("f03_r01_another_learners_lesson_is_not_found", async ({ watcher }) => {
  const page = await other.newPage();
  watcher.watch(page, ALLOWED);
  await page.goto(lessonUrl);
  await expect(page.getByText(guided.notFound, { exact: true })).toBeVisible();
});
