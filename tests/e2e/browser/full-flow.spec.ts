import { randomUUID } from "node:crypto";

import { askForCode, expect, finishSignIn, test } from "../src/browser";
import { AFTER_OWN_SUBMIT, DIAGNOSIS_QUEUE_PENDING } from "../src/failures";
import { fixtureAnswers } from "../src/fixture";
import { asRecord, textField } from "../src/json";
import {
  TrafficLog,
  chooseOption,
  openSeededExam,
  passSoundCheck,
  submitExam,
  typeAnswer,
  waitForSynced,
} from "../src/room";
import { result as resultText, room } from "../src/ui-text";
import { signIn } from "../src/users";

const QUESTIONS = 40;
/** Answers 1, 2, 3, 7 and 11 are right, 12 is wrong: five of forty. */
const EXPECTED_SCORE = 5;
const TYPED = [1, 2, 3, 7] as const;
const WRONG_OPTION = "A";
const RIGHT_OPTION = "B";
/** Never written in a question, never typed here: they must not reach the browser before the result. */
const KEY_ONLY = [
  "watercolor",
  "HB4 7QL",
  "voice recorders",
  "town library",
  "cosmetics",
  "oxygen",
];

function problemShape(body: unknown): Record<string, unknown> {
  const { status, code, title, type } = asRecord(body, "the problem");
  return { status, code, title, type };
}

test("f01_r03_f02_r03_signed_in_learner_takes_the_seeded_test_and_sees_the_result", async ({
  page,
  watcher,
}) => {
  watcher.watch(page, [401, 404, AFTER_OWN_SUBMIT, ...DIAGNOSIS_QUEUE_PENDING]);
  const traffic = new TrafficLog();
  traffic.attach(page);
  const answers = fixtureAnswers();
  expect(answers.get(1)?.raw).toBe("Fennimore");
  expect(answers.get(11)?.raw).toBe(RIGHT_OPTION);
  expect(answers.get(12)?.raw).not.toBe(WRONG_OPTION);

  const { code } = await askForCode(page, "flow");
  await finishSignIn(page, code);
  const me = await page.request.get("/api/v1/me");
  expect(me.status()).toBe(200);
  const userId = textField(await me.json(), "id");

  const { attemptId } = await openSeededExam(page, userId);
  await expect(page).toHaveURL(new RegExp(`/exam/${attemptId}$`));
  await passSoundCheck(page);
  await expect(page.getByRole("button", { name: room.submit.button, exact: true })).toBeVisible();

  const savedBefore = traffic.savedCalls;
  await typeAnswer(page, 1, "Fennimore");
  await typeAnswer(page, 2, "watercolour");
  await typeAnswer(page, 3, "  THURSDAY ");
  await typeAnswer(page, 7, "brushes");
  await chooseOption(page, 11, RIGHT_OPTION);
  await chooseOption(page, 12, WRONG_OPTION);
  await waitForSynced(page, traffic, savedBefore);

  const beforeSubmit = (await traffic.allBodies()).join("\n").toLowerCase();
  expect(beforeSubmit).toContain("question");
  for (const key of KEY_ONLY) {
    expect(beforeSubmit, `the answer "${key}" reached the browser during the exam`).not.toContain(
      key.toLowerCase(),
    );
  }

  const dialogText = await submitExam(page);
  const unanswered = QUESTIONS - TYPED.length - 2;
  expect(dialogText).toContain(`${String(unanswered)} questions have no answer`);
  for (const number of [4, 5, 6, 8, 40]) {
    expect(dialogText).toMatch(new RegExp(`(?<!\\d)${String(number)}(?!\\d)`));
  }

  await expect(page).toHaveURL(new RegExp(`/attempts/${attemptId}/result$`), { timeout: 30_000 });
  const score = resultText.score
    .replace("{{raw}}", String(EXPECTED_SCORE))
    .replace("{{max}}", String(QUESTIONS));
  await expect(page.getByText(score, { exact: true })).toBeVisible({ timeout: 30_000 });
  if ((await page.getByText(/^Estimated band/).count()) > 0) {
    await expect(page.getByText(resultText.estimate, { exact: true })).toBeVisible();
  }
  const rowOf = (number: number) =>
    page.getByRole("listitem").filter({ hasText: `Question ${String(number)}. Your answer:` });
  await expect(rowOf(12)).toContainText(WRONG_OPTION);
  await expect(rowOf(12)).toContainText(resultText.row.incorrect);
  await expect(rowOf(4)).toContainText(resultText.row.none);
  await expect(rowOf(3)).toContainText(resultText.row.correct);

  // The control: once the result is open, the key of an unanswered question is in the traffic.
  const afterwards = (await traffic.allBodies()).join("\n").toLowerCase();
  expect(afterwards).toContain("twelve");

  const mine = await page.request.get(`/api/v1/attempts/${attemptId}/result`);
  expect(mine.status()).toBe(200);
  const stranger = await signIn("other");
  const theirs = await stranger.client.send("GET", `/api/v1/attempts/${attemptId}/result`, {
    jar: stranger.jar,
  });
  const unknown = await stranger.client.send("GET", `/api/v1/attempts/${randomUUID()}/result`, {
    jar: stranger.jar,
  });
  expect(theirs.status).toBe(404);
  expect(unknown.status).toBe(404);
  expect(problemShape(theirs.json)).toEqual(problemShape(unknown.json));

  const again = await page.request.get(`/api/v1/attempts/${attemptId}/result`);
  expect(asRecord(await again.json(), "the result")["raw"]).toEqual(
    asRecord(await mine.json(), "the result")["raw"],
  );
  await page.reload();
  await expect(page.getByText(score, { exact: true })).toBeVisible({ timeout: 30_000 });
  await expect(rowOf(12)).toContainText(resultText.row.incorrect);
});
