import type { Page, Response } from "@playwright/test";

import { expect } from "@playwright/test";

import { library, room } from "./ui-text";
import { seedFixtureTest } from "./seed";

const SECONDS_PER_MINUTE = 60;
const CONTROL_STATE_MS = 15_000;
const START_MS = 60_000;

/** Every answer the browser got from the server: how many saves worked, and what the bodies said. */
export class TrafficLog {
  private readonly bodies: Promise<string>[] = [];
  savedCalls = 0;

  attach(page: Page): void {
    page.on("response", (response) => {
      this.watch(response);
    });
  }

  private watch(response: Response): void {
    const request = response.request();
    if (
      request.method() === "PATCH" &&
      /\/api\/v1\/attempts\/[^/]+\/responses$/.test(response.url()) &&
      response.status() < 300
    ) {
      this.savedCalls += 1;
    }
    const type = response.headers()["content-type"] ?? "";
    if (type.includes("json")) {
      this.bodies.push(response.text().catch(() => ""));
    }
  }

  /** The JSON bodies seen so far. */
  async allBodies(): Promise<string[]> {
    return Promise.all(this.bodies);
  }
}

export interface StartedExam {
  testId: string;
  title: string;
  attemptId: string;
}

/** Puts the sample test in the library of the signed-in user, opens it and starts its Listening exam. */
export async function openSeededExam(page: Page, userId: string): Promise<StartedExam> {
  const testId = await seedFixtureTest(userId);
  await page.goto("/library");
  await page.getByRole("link", { name: /^AI-written test 1/ }).click();
  await expect(page).toHaveURL(new RegExp(`/library/tests/${testId}`));
  const attemptId = await startExam(page);
  return { testId, title: "AI-written test 1", attemptId };
}

/** Starts the Listening exam of the test whose page is open; answers the new attempt's id. */
export async function startExam(page: Page): Promise<string> {
  const section = page.getByRole("list", { name: library.sections.list }).getByRole("listitem");
  await section.getByRole("button", { name: library.sections.exam }).click();
  const dialog = page.getByRole("dialog", { name: library.start.title });
  await dialog.getByRole("button", { name: library.start.confirm, exact: true }).click();
  await expect(page).toHaveURL(/\/exam\/[0-9a-f-]{36}/, { timeout: START_MS });
  return /\/exam\/([0-9a-f-]{36})/.exec(page.url())?.[1] ?? "";
}

/** Waits for the four audio parts, confirms the sound and presses Start. */
export async function passSoundCheck(page: Page): Promise<void> {
  const ready = page.getByText(room.soundCheck.ready, { exact: true });
  await expect(ready).toHaveCount(4, { timeout: START_MS });
  await expect(page.getByLabel(room.soundCheck.volume)).toBeVisible();
  await page.getByRole("button", { name: room.soundCheck.confirm, exact: true }).click();
  await expect(
    page.getByRole("button", { name: room.soundCheck.confirmed, exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: room.start.button, exact: true }).click();
  await expect(page.getByRole("timer")).toHaveText(/\d\d:\d\d/, { timeout: START_MS });
}

/** Seconds left on the clock of the room. */
export async function clockSeconds(page: Page): Promise<number> {
  const text = (await page.getByRole("timer").textContent()) ?? "";
  const pieces = text.split(":").map(Number);
  if (pieces.length < 2 || pieces.some(Number.isNaN)) {
    return Number.NaN;
  }
  return pieces.reduce((total, piece) => total * SECONDS_PER_MINUTE + piece, 0);
}

export function partOf(number: number): number {
  return Math.ceil(number / 10);
}

async function showQuestion(page: Page, number: number): Promise<void> {
  const part = partOf(number);
  const bar = page.getByRole("group", { name: room.bar.parts });
  const current = bar.getByRole("button", {
    name: room.bar.part.replace("{{part}}", String(part)),
  });
  if ((await current.getAttribute("aria-current")) !== "true") {
    await current.click();
    await expect(current).toHaveAttribute("aria-current", "true");
  }
}

function questionName(number: number): RegExp {
  return new RegExp(`^Question ${String(number)}(?!\\d)`);
}

/** Types into a fill-in question and leaves the field, which saves the answer. */
export async function typeAnswer(page: Page, number: number, text: string): Promise<void> {
  await showQuestion(page, number);
  const field = page.getByRole("textbox", { name: questionName(number) });
  await field.fill(text);
  await field.blur();
}

export async function chooseOption(page: Page, number: number, letter: string): Promise<void> {
  await showQuestion(page, number);
  const group = page.getByRole("group", { name: questionName(number) });
  await group.getByRole("radio", { name: new RegExp(`^${letter}\\b`) }).check();
}

/** Picks a letter in a matching, map or diagram question. */
export async function selectLetter(page: Page, number: number, letter: string): Promise<void> {
  await showQuestion(page, number);
  await page.getByRole("combobox", { name: questionName(number) }).selectOption(letter);
}

/** Ticks the letters of a "choose N answers" block that starts at `from` and ends at `to`. */
export async function checkLetters(
  page: Page,
  from: number,
  to: number,
  letters: readonly string[],
): Promise<void> {
  await showQuestion(page, from);
  const legend = room.choice.manyLegend
    .replace("{{from}}", String(from))
    .replace("{{to}}", String(to))
    .replace("{{count}}", String(to - from + 1));
  const group = page.getByRole("group", { name: new RegExp(legend) });
  for (const letter of letters) {
    await group.getByRole("checkbox", { name: new RegExp(`^${letter}\\b`) }).check();
  }
}

export async function expectAnswer(page: Page, number: number, text: string): Promise<void> {
  await showQuestion(page, number);
  await expect(page.getByRole("textbox", { name: questionName(number) })).toHaveValue(text);
}

/** Waits until no answer is waiting and the server took at least one more save than at `savedBefore`. */
export async function waitForSynced(
  page: Page,
  log: TrafficLog,
  savedBefore: number,
): Promise<void> {
  await expect.poll(() => log.savedCalls > savedBefore, { timeout: CONTROL_STATE_MS }).toBe(true);
  await expect(page.getByText(/^Not synced yet/)).toHaveCount(0, { timeout: CONTROL_STATE_MS });
}

/** Opens the submit dialog and confirms it; answers the dialog's text for the caller to check. */
export async function submitExam(page: Page): Promise<string> {
  await page.getByRole("button", { name: room.submit.button, exact: true }).click();
  const dialog = page.getByRole("dialog", { name: room.submit.title });
  await expect(dialog).toBeVisible();
  const text = (await dialog.textContent()) ?? "";
  await dialog.getByRole("button", { name: room.submit.confirm, exact: true }).click();
  return text;
}
