import { randomUUID } from "node:crypto";

import type { Page } from "@playwright/test";

import { askForCode, expect, finishSignIn, newEnglishContext, test } from "../src/browser";
import { fixtureAnswers } from "../src/fixture";
import { asRecord, textField } from "../src/json";
import {
  TrafficLog,
  chooseOption,
  clockSeconds,
  expectAnswer,
  openSeededExam,
  passSoundCheck,
  submitExam,
  typeAnswer,
  waitForSynced,
} from "../src/room";
import { result as resultText, room } from "../src/ui-text";
import { signIn } from "../src/users";

const QUESTIONS = 40;
const SECONDS_BEFORE_THE_CUT = 30;
const TEST_TIMEOUT_MS = 150_000;
const POLL = { timeout: 60_000, intervals: [500] };
/** The identity service lets one address ask for a new code once every 60 seconds. */
const RESEND_AFTER_MS = 60_000;
const RESEND_POLL = { timeout: RESEND_AFTER_MS + 15_000, intervals: [1_000] };

/** The first accepted variant of the fixture's answer: what a learner would type. */
function answerOf(number: number): string {
  const found = fixtureAnswers().get(number)?.variants[0];
  if (found === undefined) {
    throw new Error(`The fixture has no answer for question ${String(number)}`);
  }
  return found;
}

interface Running {
  email: string;
  userId: string;
  attemptId: string;
  traffic: TrafficLog;
  codeAskedAt: number;
}

async function signInAndStart(page: Page, label: string): Promise<Running> {
  const traffic = new TrafficLog();
  traffic.attach(page);
  const { code, email } = await askForCode(page, label);
  const codeAskedAt = Date.now();
  await finishSignIn(page, code);
  const me = await page.request.get("/api/v1/me");
  expect(me.status()).toBe(200);
  const userId = textField(await me.json(), "id");
  const { attemptId } = await openSeededExam(page, userId);
  await passSoundCheck(page);
  return { email, userId, attemptId, traffic, codeAskedAt };
}

async function stateOf(page: Page, attemptId: string): Promise<string> {
  const reply = await page.request.get(`/api/v1/attempts/${attemptId}`);
  expect(reply.status()).toBe(200);
  return textField(await reply.json(), "state");
}

async function expectScore(page: Page, attemptId: string, raw: number): Promise<void> {
  await expect(page).toHaveURL(new RegExp(`/attempts/${attemptId}/result$`), { timeout: 30_000 });
  const score = resultText.score
    .replace("{{raw}}", String(raw))
    .replace("{{max}}", String(QUESTIONS));
  await expect(page.getByText(score, { exact: true })).toBeVisible({ timeout: 30_000 });
}

async function leaseNeverLost(traffic: TrafficLog): Promise<void> {
  const bodies = (await traffic.allBodies()).join("\n");
  expect(bodies).not.toContain("ATTEMPT_LEASE_LOST");
}

test.describe("connection", () => {
  test.setTimeout(TEST_TIMEOUT_MS);

  test("f02_r09_network_cut_at_30s_loses_no_answer", async ({ page, context, watcher }) => {
    watcher.watch(page, [401]);
    const running = await signInAndStart(page, "offline");
    const { attemptId, traffic } = running;
    const savedBefore = traffic.savedCalls;
    for (const number of [1, 2, 3, 4, 5, 6]) {
      await typeAnswer(page, number, answerOf(number));
    }
    await waitForSynced(page, traffic, savedBefore);

    const startedAt = await clockSeconds(page);
    await expect
      .poll(async () => startedAt - (await clockSeconds(page)), POLL)
      .toBeGreaterThanOrEqual(SECONDS_BEFORE_THE_CUT);

    await context.setOffline(true);
    for (const number of [7, 8, 9, 10]) {
      await typeAnswer(page, number, answerOf(number));
    }
    await expect(page.getByText(/^Offline\./)).toBeVisible();
    await expect(page.getByText(/^Not synced yet/)).toBeVisible();

    const savedWhileOffline = traffic.savedCalls;
    await context.setOffline(false);
    await waitForSynced(page, traffic, savedWhileOffline);
    await expect(page.getByText(/^Offline\./)).toHaveCount(0);
    await expect.poll(() => stateOf(page, attemptId), POLL).toBe("listening");
    await leaseNeverLost(traffic);

    await submitExam(page);
    await expectScore(page, attemptId, 10);
  });

  test("f02_r10_closed_tab_keeps_the_answers", async ({ page, context, watcher }) => {
    watcher.watch(page, [401]);
    const running = await signInAndStart(page, "closed");
    const { attemptId, traffic } = running;
    const savedBefore = traffic.savedCalls;
    for (const number of [1, 2, 3]) {
      await typeAnswer(page, number, answerOf(number));
    }
    await chooseOption(page, 11, answerOf(11));
    await waitForSynced(page, traffic, savedBefore);
    await typeAnswer(page, 4, answerOf(4));
    await typeAnswer(page, 5, answerOf(5));
    const before = await clockSeconds(page);

    await page.close();
    const reopened = await context.newPage();
    watcher.watch(reopened, [401]);
    const again = new TrafficLog();
    again.attach(reopened);
    await reopened.goto(`/exam/${attemptId}`);
    await reopened.getByRole("button", { name: room.claim.button, exact: true }).click();
    const proceed = reopened.getByRole("button", { name: room.start.continue, exact: true });
    await expect(reopened.getByRole("timer")).toHaveText(/\d\d:\d\d/);
    if (await proceed.isVisible()) {
      await proceed.click();
    }
    for (const number of [1, 2, 3, 4, 5]) {
      await expectAnswer(reopened, number, answerOf(number));
    }
    expect(await clockSeconds(reopened)).toBeLessThanOrEqual(before);
    await waitForSynced(reopened, again, 0);

    await submitExam(reopened);
    await expectScore(reopened, attemptId, 6);
  });

  test("f02_r10_second_device_takes_over_without_losing_answers", async ({
    page,
    browser,
    watcher,
  }) => {
    watcher.watch(page, [401, 409]);
    const first = await signInAndStart(page, "device");
    const { attemptId, traffic } = first;
    const savedBefore = traffic.savedCalls;
    for (const number of [1, 2, 3, 4]) {
      await typeAnswer(page, number, answerOf(number));
    }
    await waitForSynced(page, traffic, savedBefore);

    const otherContext = await newEnglishContext(browser);
    try {
      const second = await otherContext.newPage();
      watcher.watch(second, [401]);
      const secondTraffic = new TrafficLog();
      secondTraffic.attach(second);
      await expect
        .poll(() => Date.now() - first.codeAskedAt >= RESEND_AFTER_MS, RESEND_POLL)
        .toBe(true);
      const { code } = await askForCode(second, "device", first.email);
      await finishSignIn(second, code);
      await second.goto(`/exam/${attemptId}`);
      await expect(second.getByRole("heading", { name: room.claim.title })).toBeVisible();
      await second.getByRole("button", { name: room.claim.button, exact: true }).click();
      const proceed = second.getByRole("button", { name: room.start.continue, exact: true });
      await expect(second.getByRole("timer")).toHaveText(/\d\d:\d\d/);
      if (await proceed.isVisible()) {
        await proceed.click();
      }
      for (const number of [1, 2, 3, 4]) {
        await expectAnswer(second, number, answerOf(number));
      }
      const secondBefore = secondTraffic.savedCalls;
      await typeAnswer(second, 5, answerOf(5));
      await typeAnswer(second, 6, answerOf(6));
      await waitForSynced(second, secondTraffic, secondBefore);

      await expect(page.getByText(room.lost.title)).toBeVisible(POLL);
      await expect(page.getByRole("textbox", { name: /^Question 1(?!\d)/ })).toHaveAttribute(
        "readonly",
        "",
      );
      for (const number of [1, 2, 3, 4]) {
        await expectAnswer(page, number, answerOf(number));
      }

      await submitExam(second);
      await expectScore(second, attemptId, 6);

      const stranger = await signIn("device-c");
      for (const path of [
        `/api/v1/attempts/${attemptId}`,
        `/api/v1/attempts/${attemptId}/result`,
      ]) {
        const known = await stranger.client.send("GET", path, { jar: stranger.jar });
        const unknown = await stranger.client.send("GET", path.replace(attemptId, randomUUID()), {
          jar: stranger.jar,
        });
        expect(known.status, path).toBe(404);
        expect(unknown.status, path).toBe(404);
        expect(asRecord(known.json, "the problem")["code"]).toEqual(
          asRecord(unknown.json, "the problem")["code"],
        );
      }
    } finally {
      await otherContext.close();
    }
  });
});
