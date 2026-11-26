import { expect, test } from "@playwright/test";

import { waitForCode } from "../src/mail";
import type { MailDeps } from "../src/mail";

function deps(answers: unknown[], clock: { now: number }, calls: string[]): MailDeps {
  let index = 0;
  return {
    mailpitUrl: "http://mailpit.test:8025",
    fetchJson: (url) => {
      calls.push(url);
      const answer = answers[Math.min(index, answers.length - 1)];
      index += 1;
      return Promise.resolve(answer);
    },
    now: () => clock.now,
    sleep: (milliseconds) => {
      clock.now += milliseconds;
      return Promise.resolve();
    },
    timeoutMs: 5000,
    pollMs: 500,
  };
}

test("f10_r03_code_comes_from_the_newest_mail_to_the_address", async () => {
  const calls: string[] = [];
  const answer = {
    messages: [
      { Snippet: "Your code is 482913. It works for 10 minutes. Sent in 2026." },
      { Snippet: "Your code is 111111." },
    ],
  };
  const code = await waitForCode("e2e-a-0a1b2c3d@example.test", deps([answer], { now: 0 }, calls));
  expect(code).toBe("482913");
  expect(calls).toEqual([
    "http://mailpit.test:8025/api/v1/search?query=to%3Ae2e-a-0a1b2c3d%40example.test",
  ]);
});

test("f10_r03_code_waits_for_the_mail_and_ignores_numbers_that_are_not_six_digits", async () => {
  const clock = { now: 0 };
  const answers = [
    { messages: [] },
    { messages: [{ Snippet: "Year 2026, order 1234567, call 12345." }] },
    { messages: [{ Snippet: "Year 2026. Code: 305522 (10 minutes)" }] },
  ];
  expect(await waitForCode("a@example.test", deps(answers, clock, []))).toBe("305522");
  expect(clock.now).toBe(1000);
});

test("f10_r03_waiting_for_mail_stops_at_the_deadline", async () => {
  const clock = { now: 0 };
  const calls: string[] = [];
  let message = "";
  try {
    await waitForCode("late@example.test", deps([{ messages: [] }], clock, calls));
  } catch (error) {
    message = error instanceof Error ? error.message : String(error);
  }
  expect(message).toContain("late@example.test");
  expect(message).not.toMatch(/\b\d{6}\b/);
  expect(calls.length).toBeLessThanOrEqual(11);
  expect(clock.now).toBeGreaterThanOrEqual(5000);
});
