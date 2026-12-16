import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

import type { Locator, Page, Request } from "@playwright/test";

import { askForCode, expect, finishSignIn, test } from "../src/browser";
import { AFTER_OWN_SUBMIT, DIAGNOSIS_QUEUE_PENDING } from "../src/failures";
import { fixtureAnswers } from "../src/fixture";
import { asRecord, listField, textField } from "../src/json";
import {
  TrafficLog,
  checkLetters,
  chooseOption,
  openSeededExam,
  passSoundCheck,
  selectLetter,
  startExam,
  submitExam,
  typeAnswer,
  waitForSynced,
} from "../src/room";
import { diagnosis, errorBook, result as resultText } from "../src/ui-text";

const LEARN_SCRIPT = fileURLToPath(new URL("../../../scripts/learn.py", import.meta.url));
const QUESTIONS = 40;
const SCORE = 33;
const RUN_TIMEOUT_MS = 5 * 60_000;
const LEARNING_MS = 60_000;
const REPORT_MS = 60_000;

/** Questions 1 to 5 and 11, 12 are answered wrong on purpose; `""` leaves the question empty. */
const WRONG: ReadonlyMap<number, string> = new Map([
  [1, "Fenimore"],
  [2, "watercolours"],
  [3, "Monday"],
  [4, ""],
  [5, "70"],
  [11, "A"],
  [12, "A"],
]);

const range = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, index) => from + index);
const CHOICE = range(11, 14);
const SELECT = [...range(15, 18), ...range(24, 27), ...range(36, 38)];

type Cause = keyof typeof diagnosis.cause & keyof typeof errorBook.cause;

async function answerAll(page: Page): Promise<void> {
  const key = fixtureAnswers();
  const given = (number: number) => WRONG.get(number) ?? key.get(number)?.variants[0] ?? "";
  for (const number of range(1, QUESTIONS)) {
    if (number === 20) {
      continue;
    }
    if (number === 19) {
      await checkLetters(page, 19, 20, [given(19), given(20)]);
    } else if (CHOICE.includes(number)) {
      await chooseOption(page, number, given(number));
    } else if (SELECT.includes(number)) {
      await selectLetter(page, number, given(number));
    } else if (given(number) !== "") {
      await typeAnswer(page, number, given(number));
    }
  }
}

const patternName = (type: keyof typeof errorBook.pattern.code, cause: Cause) =>
  errorBook.pattern.name
    .replace("{{type}}", errorBook.pattern.code[type])
    .replace("{{cause}}", errorBook.cause[cause]);

const recentCount = (count: number) => errorBook.count7d.replace("{{count}}", String(count));

async function getJson(page: Page, path: string): Promise<Record<string, unknown>> {
  const reply = await page.request.get(path);
  expect(reply.status(), path).toBe(200);
  return asRecord(await reply.json(), path);
}

/** Learning reads a grade some seconds after the submit: asks until the queue has its items. */
async function waitForQueue(page: Page, attemptId: string, length: number) {
  const path = `/api/v1/attempts/${attemptId}/diagnoses`;
  let queue: Record<string, unknown>[] = [];
  let remaining = 0;
  await expect
    .poll(
      async () => {
        const reply = await page.request.get(path);
        if (reply.status() !== 200) {
          return reply.status();
        }
        const body = asRecord(await reply.json(), path);
        queue = listField(body, "queue");
        remaining = Number(body["remaining"]);
        return queue.length;
      },
      { timeout: LEARNING_MS },
    )
    .toBe(length);
  return { queue, remaining };
}

async function patterns(page: Page, tab: "all" | "fixed") {
  const body = await getJson(page, `/api/v1/error-patterns?tab=${tab}`);
  return listField(body, "items");
}

async function openResult(page: Page, attemptId: string, score: number): Promise<void> {
  await expect(page).toHaveURL(new RegExp(`/attempts/${attemptId}/result$`), { timeout: 30_000 });
  const text = resultText.score
    .replace("{{raw}}", String(score))
    .replace("{{max}}", String(QUESTIONS));
  await expect(page.getByText(text, { exact: true })).toBeVisible({ timeout: 30_000 });
}

async function openQueueFromResult(page: Page, wrong: number): Promise<void> {
  await page.reload();
  const name = resultText.diagnose.replace("{{count}}", String(wrong));
  await page.getByRole("link", { name, exact: true }).click();
  await expect(page.getByRole("heading", { name: diagnosis.queue.title })).toBeVisible();
}

const stepTitle = (page: Page, name: string) =>
  page.getByRole("heading", { level: 2, name, exact: true });

const next = (page: Page) => page.getByRole("button", { name: diagnosis.next, exact: true });

async function expectQuestion(page: Page, number: number): Promise<void> {
  const heading = diagnosis.question.heading.replace("{{numbers}}", String(number));
  await expect(page.getByRole("heading", { name: heading, exact: true })).toBeVisible();
}

/** Says whether each key word is known; the first one can be answered "No". */
async function answerKeywords(page: Page, firstKnown: boolean): Promise<void> {
  await expect(stepTitle(page, diagnosis.steps.keywords)).toBeVisible();
  const progress = page.getByText(/^Word \d+ of \d+$/);
  const total = Number(/of (\d+)$/.exec((await progress.textContent()) ?? "")?.[1]);
  expect(total).toBeGreaterThan(0);
  for (const current of range(1, total)) {
    await expect(progress).toHaveText(
      diagnosis.keywords.progress
        .replace("{{current}}", String(current))
        .replace("{{total}}", String(total)),
    );
    const known = current > 1 || firstKnown;
    const name = known ? diagnosis.keywords.yes : diagnosis.keywords.no;
    await page.getByRole("button", { name, exact: true }).click();
  }
}

/** Plays the sentence twice (the transcript shows after the second time) and writes `heard`. */
async function listenTwice(page: Page, heard: string): Promise<void> {
  const transcript = page.getByRole("blockquote", { name: diagnosis.listen.transcript });
  await page.getByRole("button", { name: diagnosis.listen.play, exact: true }).click();
  await expect(page.getByText("Played 1 times", { exact: true })).toBeVisible();
  await expect(transcript).toHaveCount(0);
  await page.getByRole("button", { name: diagnosis.listen.again, exact: true }).click();
  await expect(page.getByText("Played 2 times", { exact: true })).toBeVisible();
  await expect(transcript).toContainText("85 pounds");
  await page.getByLabel(diagnosis.listen.answerAgain).fill(heard);
}

const radio = (page: Page, name: string): Locator => page.getByRole("radio", { name, exact: true });

/** On the cause step: the suggestion is marked and already chosen; picks `chosen` and saves. */
async function chooseCause(page: Page, suggested: Cause, chosen: Cause): Promise<void> {
  await expect(stepTitle(page, diagnosis.steps.cause)).toBeVisible();
  const marked = radio(page, `${diagnosis.cause[suggested]} ${diagnosis.cause.suggested}`);
  await expect(marked).toBeChecked();
  if (chosen !== suggested) {
    await radio(page, diagnosis.cause[chosen]).check();
  }
  await page.getByRole("button", { name: diagnosis.save, exact: true }).click();
}

async function diagnoseFive(page: Page): Promise<Request> {
  await page.getByRole("button", { name: diagnosis.queue.start, exact: true }).click();

  await expectQuestion(page, 1);
  await next(page).click();
  await answerKeywords(page, true);
  await expect(stepTitle(page, diagnosis.steps.listen)).toBeVisible();
  await next(page).click();
  const saving = page.waitForRequest(
    (request) => request.method() === "POST" && /\/diagnoses\/[0-9a-f-]{36}$/.test(request.url()),
  );
  await chooseCause(page, "SPELLING", "SPELLING");
  const saved = await saving;

  await expectQuestion(page, 2);
  await next(page).click();
  await answerKeywords(page, true);
  await next(page).click();
  await chooseCause(page, "SPELLING", "SPELLING");

  await expectQuestion(page, 3);
  await next(page).click();
  await answerKeywords(page, false);
  await next(page).click();
  await chooseCause(page, "UNKNOWN_WORD", "UNKNOWN_WORD");

  await expectQuestion(page, 4);
  await radio(page, diagnosis.look.blank.NOT_IN_TIME).check();
  await next(page).click();
  await answerKeywords(page, true);
  await next(page).click();
  await chooseCause(page, "NOT_IN_TIME", "NOT_IN_TIME");

  await expectQuestion(page, 5);
  await next(page).click();
  await answerKeywords(page, true);
  await listenTwice(page, "70");
  await next(page).click();
  await chooseCause(page, "NOT_HEARD", "CARELESS");

  await expect(page.getByText(diagnosis.queue.finished, { exact: true })).toBeVisible();
  return saved;
}

/**
 * The same save sent again adds nothing: with the same key the stored reply comes back as it was,
 * and with a new key the same `op_id` answers 200 with the stored diagnosis.
 */
async function sendAgain(page: Page, saved: Request): Promise<void> {
  const first = await saved.response();
  expect(first?.status()).toBe(201);
  const stored: unknown = await first?.json();
  const headers = await saved.allHeaders();
  delete headers["content-length"];
  const repeats = [
    { key: headers["idempotency-key"] ?? "", status: 201 },
    { key: randomUUID(), status: 200 },
  ];
  for (const { key, status } of repeats) {
    const again = await page.request.post(saved.url(), {
      headers: { ...headers, "idempotency-key": key },
      data: saved.postData() ?? "",
    });
    expect(again.status()).toBe(status);
    expect(again.headers()["idempotent-replayed"]).toBe("true");
    expect(await again.json()).toEqual(stored);
  }
}

async function expectAllPatterns(page: Page): Promise<void> {
  const expected: [keyof typeof errorBook.pattern.code, Cause, number][] = [
    ["FORM_COMPLETION", "SPELLING", 2],
    ["FORM_COMPLETION", "UNKNOWN_WORD", 1],
    ["FORM_COMPLETION", "NOT_IN_TIME", 1],
    ["FORM_COMPLETION", "CARELESS", 1],
    ["MULTIPLE_CHOICE", "NEEDS_CHECK", 2],
  ];
  const items = await patterns(page, "all");
  const found = items.map((item) => [item["code"], item["cause"], item["count_7d"]].join(" "));
  expect(found.sort()).toEqual(expected.map((entry) => entry.join(" ")).sort());

  await page.goto("/error-book/all");
  const list = page.getByRole("list", { name: errorBook.all.list });
  await expect(list.getByRole("heading", { level: 3 })).toHaveCount(expected.length);
  for (const [type, cause, count] of expected) {
    const row = list
      .getByRole("listitem")
      .filter({ has: page.getByRole("heading", { name: patternName(type, cause), exact: true }) });
    await expect(row.getByText(recentCount(count), { exact: true })).toBeVisible();
  }

  const stats = await getJson(page, "/api/v1/errors/stats?range=7d");
  expect(asRecord(stats["totals"], "totals")).toMatchObject({ answered: QUESTIONS, wrong: 7 });
}

const spellingCard = (page: Page, list: string) =>
  page
    .getByRole("list", { name: list })
    .getByRole("listitem")
    .filter({
      has: page.getByRole("heading", {
        name: patternName("FORM_COMPLETION", "SPELLING"),
        exact: true,
      }),
    });

/** F09-R03: nothing is fixed until the learner says so (the screen offers it after 3 right days). */
async function markSpellingFixed(page: Page, saved: Request): Promise<void> {
  expect(await patterns(page, "fixed")).toEqual([]);
  const spelling = (await patterns(page, "all")).find((item) => item["cause"] === "SPELLING");
  const headers = { ...(await saved.allHeaders()), "idempotency-key": randomUUID() };
  delete (headers as Record<string, string>)["content-length"];
  const marked = await page.request.post(
    `/api/v1/error-patterns/${textField(spelling, "id")}/status`,
    { headers, data: { status: "fixed" } },
  );
  expect(marked.status()).toBe(200);
  await page.goto("/error-book/fixed");
  await expect(
    spellingCard(page, errorBook.fixed.list).getByText(errorBook.status.fixed, { exact: true }),
  ).toBeVisible();
}

/** F09-R07: the same mistake in a second attempt brings the fixed pattern back. */
async function makeTheMistakeAgain(page: Page, testId: string): Promise<void> {
  await page.goto(`/library/tests/${testId}`);
  const attemptId = await startExam(page);
  await passSoundCheck(page);
  const traffic = new TrafficLog();
  traffic.attach(page);
  const savedBefore = traffic.savedCalls;
  await typeAnswer(page, 1, "Fenimore");
  await waitForSynced(page, traffic, savedBefore);
  await submitExam(page);
  await openResult(page, attemptId, 0);

  const { queue } = await waitForQueue(page, attemptId, 5);
  expect(queue[0]?.["number"]).toBe(1);
  expect(queue[0]?.["reasons"]).toContain("RELAPSED");
  await expect
    .poll(async () => (await patterns(page, "fixed")).length, { timeout: LEARNING_MS })
    .toBe(0);
  await page.goto("/error-book/all");
  await expect(
    spellingCard(page, errorBook.all.list).getByText(errorBook.status.relapsed, { exact: true }),
  ).toBeVisible();

  await page.goto(`/attempts/${attemptId}/result`);
  // An either-order pair is diagnosed once: 40 wrong answers with two pairs are 38 to diagnose.
  await openQueueFromResult(page, QUESTIONS - 2);
  const first = page.getByRole("listitem").filter({ hasText: /^Question 1(?!\d)/ });
  await expect(first.getByText(diagnosis.queue.reason.RELAPSED, { exact: true })).toBeVisible();
}

async function suggestionsReport(email: string): Promise<string> {
  const { stdout } = await promisify(execFile)(
    "python3",
    [LEARN_SCRIPT, "suggestions", "--email", email],
    { timeout: REPORT_MS },
  );
  return stdout;
}

test("f03_r06_f09_r03_exam_five_diagnoses_and_error_book", async ({ page, watcher }) => {
  test.setTimeout(RUN_TIMEOUT_MS);
  watcher.watch(page, [401, AFTER_OWN_SUBMIT, ...DIAGNOSIS_QUEUE_PENDING]);
  const traffic = new TrafficLog();
  traffic.attach(page);

  const { email, code } = await askForCode(page, "slice2");
  await finishSignIn(page, code);
  const me = await getJson(page, "/api/v1/me");
  const { testId, attemptId } = await openSeededExam(page, textField(me, "id"));
  await passSoundCheck(page);
  const savedBefore = traffic.savedCalls;
  await answerAll(page);
  await waitForSynced(page, traffic, savedBefore);
  await submitExam(page);
  await openResult(page, attemptId, SCORE);

  const { queue, remaining } = await waitForQueue(page, attemptId, 5);
  expect(queue.map((item) => item["number"])).toEqual([1, 2, 3, 4, 5]);
  expect(remaining).toBe(2);
  await openQueueFromResult(page, QUESTIONS - SCORE);
  await expect(
    page.getByText(diagnosis.queue.remaining.replace("{{count}}", "2"), { exact: true }),
  ).toBeVisible();

  const saved = await diagnoseFive(page);
  await sendAgain(page, saved);
  await expectAllPatterns(page);
  await markSpellingFixed(page, saved);
  await makeTheMistakeAgain(page, testId);

  const report = await suggestionsReport(email);
  console.log(report);
  expect(report).toContain("Accepted: 4 of 5 (80%)");
});
