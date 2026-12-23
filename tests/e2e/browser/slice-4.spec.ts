import { randomUUID } from "node:crypto";

import type { Browser, Locator, Page, Response } from "@playwright/test";

import lessonTopic from "../../../content/grammar/topics/GR-1-01.json" with { type: "json" };
import gameTopic from "../../../content/grammar/topics/GR-2-01.json" with { type: "json" };
import { askForCode, expect, finishSignIn, newEnglishContext, test } from "../src/browser";
import type { Watcher } from "../src/browser";
import { AFTER_OWN_SUBMIT, DIAGNOSIS_QUEUE_PENDING } from "../src/failures";
import type { AllowedFailure } from "../src/failures";
import { asRecord, listField, textField } from "../src/json";
import { submitExam } from "../src/room";
import { seedFixtureTest } from "../src/seed";
import { addDays, msUntilSafeStart, noonOf, studyDay } from "../src/study-day";
import { account, grammar, guided, home, onboarding, plan, settings, vocab } from "../src/ui-text";

const RUN_TIMEOUT_MS = 12 * 60_000;
const GRADING_MS = 60_000;
/** A level-1 lesson has two "fix the error" exercises and a round needs four. */
const SMALL_TOPIC = "GR-1-02";
const ONBOARDING_STEPS = ["1", "2", "3", "4", "5"] as const;
const WRONG = "zzz";

const ALLOWED: readonly AllowedFailure[] = [
  401,
  AFTER_OWN_SUBMIT,
  ...DIAGNOSIS_QUEUE_PENDING,
  { status: 404, code: "NOT_ENOUGH_EXERCISES", method: "POST", path: /\/grammar\/sessions$/ },
];

interface Item {
  kind: string;
  state: string;
  reason: string;
}

interface Exercise {
  kind: string;
  text: string | null;
  options: string[];
  origin: keyof typeof grammar.origin;
}

const fill = (text: string, values: Record<string, string | number>) =>
  Object.entries(values).reduce(
    (done, [name, value]) => done.replace(`{{${name}}}`, String(value)),
    text,
  );

const button = (scope: Page | Locator, name: string) =>
  scope.getByRole("button", { name, exact: true });
const link = (scope: Page | Locator, name: string) =>
  scope.getByRole("link", { name, exact: true });
const stepHeading = (page: Page, name: string) =>
  page.getByRole("heading", { level: 2, name, exact: true });
const rows = (page: Page) => page.getByRole("main").locator("li", { has: page.locator("h3") });
const rowOf = (page: Page, title: string) =>
  rows(page).filter({ has: page.getByRole("heading", { name: title, exact: true }) });
const runBar = (page: Page) => page.getByRole("region", { name: home.bar.label });
const menu = (page: Page, name: string) =>
  link(page.getByRole("navigation", { name: "Main menu" }), name);
const exerciseBox = (page: Page) =>
  page.getByRole("region", { name: grammar.exercise.region, exact: true });

const answerTo = (page: Page, method: string, path: RegExp): Promise<Response> =>
  page.waitForResponse(
    (response) =>
      response.request().method() === method && path.test(new URL(response.url()).pathname),
  );

async function getJson(page: Page, path: string): Promise<Record<string, unknown>> {
  const reply = await page.request.get(path);
  expect(reply.status(), path).toBe(200);
  return asRecord(await reply.json(), path);
}

async function todaysSession(page: Page): Promise<{ minutes: number; items: Item[] }> {
  const session = await getJson(page, "/api/v1/daily-session");
  return {
    minutes: Number(session["minutes_planned"]),
    items: listField(session, "items").map((item) => ({
      kind: textField(item, "kind"),
      state: textField(item, "state"),
      reason: textField(item["reason"], "code"),
    })),
  };
}

const kindsOfToday = async (page: Page) =>
  (await todaysSession(page)).items.map((item) => item.kind);

const stateOfToday = async (page: Page, kind: string) =>
  (await todaysSession(page)).items.find((item) => item.kind === kind)?.state;

async function startedExercises(started: Promise<Response>): Promise<Exercise[]> {
  const reply = await started;
  expect(reply.ok(), await reply.text()).toBe(true);
  return listField(await reply.json(), "exercises") as unknown as Exercise[];
}

async function startSignedIn(page: Page): Promise<void> {
  const { code } = await askForCode(page, "slice4");
  await finishSignIn(page, code);
  await seedFixtureTest(textField(await getJson(page, "/api/v1/me"), "id"));
}

/** Every step of the first run is skipped, so the day keeps its 20 minutes. */
async function firstRun(page: Page): Promise<void> {
  for (const step of ONBOARDING_STEPS) {
    await expect(
      page.getByRole("heading", { name: onboarding.steps[step].title, exact: true }),
    ).toBeVisible();
    await button(page, onboarding.skip).click();
  }
  await expect(page.getByLabel(plan.minutes)).toHaveValue("20");
  await link(page, onboarding.final.start).click();
  await expect(page.getByRole("heading", { name: home.today.title, exact: true })).toBeVisible();
}

async function proposedDay(page: Page): Promise<void> {
  await expect(rows(page).first()).toBeVisible();
  const { minutes, items } = await todaysSession(page);
  expect(minutes).toBeLessThanOrEqual(20);
  expect(items.map((item) => item.kind)).toContain("listening_guided");
  await expect(rows(page)).toHaveCount(items.length);
  await expect(page.getByText(fill(home.today.planned, { count: minutes }))).toBeVisible();
  for (const row of await rows(page).all()) {
    const reason = row.locator("p").nth(1);
    await expect(reason).not.toBeEmpty();
    await expect(reason).not.toHaveText(home.reason.UNKNOWN);
  }
}

/** Saves one word and forgets it yesterday, so both of its memories are due today. */
async function makeOneWordDue(page: Page): Promise<void> {
  await page.goto("/vocabulary/words");
  await button(page, vocab.add.button).first().click();
  const dialog = page.getByRole("dialog", { name: vocab.add.title });
  await dialog.getByRole("textbox", { name: vocab.add.word, exact: true }).fill("cat");
  await button(dialog, vocab.add.lookup).click();
  await dialog.getByRole("radio").first().check();
  await dialog
    .getByRole("textbox", { name: vocab.add.sentence, exact: true })
    .fill("The cat sat by the door.");
  const saving = answerTo(page, "POST", /^\/api\/v1\/cards$/);
  await button(dialog, vocab.add.save).click();
  const saved = await saving;
  expect(saved.status()).toBe(201);
  await expect(dialog.getByText(vocab.add.saved, { exact: true })).toBeVisible();

  const headers = await saved.request().allHeaders();
  delete headers["content-length"];
  const cardId = textField(await saved.json(), "id");
  const at = noonOf(addDays(studyDay(new Date()), -1));
  const reply = await page.request.post("/api/v1/sync/reviews", {
    headers: { ...headers, "idempotency-key": randomUUID() },
    data: {
      items: ["read", "listen"].map((memory) => ({
        op_id: randomUUID(),
        card_id: cardId,
        memory,
        game: "flashcard",
        rating: "again",
        elapsed_ms: 1500,
        reviewed_at: at,
      })),
    },
  });
  expect(reply.status(), await reply.text()).toBe(200);
  expect(asRecord(await reply.json(), "the sync")["rejected"]).toEqual([]);
}

/** The review is read with the keyboard alone, so the games stay off on this device. */
async function turnGamesOff(page: Page): Promise<void> {
  await page.goto("/vocabulary");
  const games = page.getByRole("checkbox", { name: vocab.today.games, exact: true });
  await games.uncheck();
  await expect(games).not.toBeChecked();
}

async function moveUp(page: Page, row: Locator): Promise<void> {
  const before = await rows(page).locator("h3").allTextContents();
  await button(row, home.edit.change).click();
  await button(row, home.edit.moveUp).click();
  await expect.poll(() => rows(page).locator("h3").allTextContents()).not.toEqual(before);
  await expect(button(row, home.edit.change)).toBeFocused();
}

/** "Propose again" brings the words in, "Add…" the lesson; then the order is made the learner's. */
async function makeWordsGrammarListening(page: Page): Promise<void> {
  await page.goto("/");
  await button(page, home.edit.rebuild).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel(home.edit.length).selectOption("20");
  await button(dialog, home.edit.confirmRebuild).click();
  await expect(dialog).toHaveCount(0);
  const words = rowOf(page, home.kind.vocab_review);
  await expect(words).toContainText(home.reason.REVIEW_DUE.split("{{")[0] as string);

  await button(page, home.edit.add).click();
  await dialog.getByLabel(home.edit.kind).selectOption("grammar_lesson");
  await button(dialog, home.edit.confirmAdd).click();
  await expect(dialog).toHaveCount(0);
  const lesson = rows(page).filter({ hasText: home.reason.ADDED_BY_YOU });
  await expect(lesson).toHaveCount(1);

  // A skill not heard yet is proposed first, so both new tasks move up past it.
  await expect
    .poll(() => kindsOfToday(page))
    .toEqual(["listening_guided", "vocab_review", "grammar_lesson"]);
  await moveUp(page, words);
  await moveUp(page, lesson);
  await expect
    .poll(() => kindsOfToday(page))
    .toEqual(["vocab_review", "grammar_lesson", "listening_guided"]);
}

async function reviewWords(page: Page): Promise<void> {
  const asked = answerTo(page, "GET", /^\/api\/v1\/reviews\/queue$/);
  await button(page, home.today.start).click();
  await expect(page).toHaveURL(/\/vocabulary\/review$/);
  const turns = listField(await (await asked).json(), "items").length;
  expect(turns).toBeGreaterThan(0);
  for (let turn = 1; turn <= turns; turn += 1) {
    const progress = fill(vocab.session.progress, { current: turn, total: turns });
    await expect(page.getByText(progress, { exact: true })).toBeVisible();
    await expect(button(page, vocab.session.show)).toBeVisible();
    await page.keyboard.press("Space");
    await expect(page.getByRole("group", { name: vocab.session.rate })).toBeVisible();
    const sent = answerTo(page, "POST", /^\/api\/v1\/sync\/reviews$/);
    await page.keyboard.press("3");
    expect((await sent).status()).toBe(200);
  }
  await expect(page.getByRole("heading", { name: vocab.end.title })).toBeVisible();
  await expect.poll(() => stateOfToday(page, "vocab_review")).toBe("done");
}

/** Answers the exercise on screen with something the answer key never accepts. */
async function answerWrongly(page: Page, exercise: Exercise): Promise<void> {
  const box = exerciseBox(page);
  if (exercise.kind === "choose_answer") {
    const key = lessonTopic.exercises.find((own) => own.text === exercise.text);
    const wrong = exercise.options.find((option) => !key?.accepted.includes(option));
    expect(key, String(exercise.text)).toBeDefined();
    await box.getByRole("radio", { name: wrong ?? "", exact: true }).check();
  } else if (exercise.kind === "reorder") {
    // The pieces are shown in an order that is never an accepted one.
    for (const piece of await box.locator("ul.grammar-pieces button").all()) {
      await piece.click();
    }
  } else {
    await box.getByRole("textbox").fill(WRONG);
  }
  await button(box, grammar.exercise.check).click();
  await expect(box.getByText(grammar.exercise.notQuite, { exact: true })).toBeVisible();
}

async function studyTheLesson(page: Page): Promise<void> {
  const started = answerTo(page, "POST", /^\/api\/v1\/grammar\/sessions$/);
  await button(runBar(page), home.bar.continue).click();
  await expect(page).toHaveURL(new RegExp(`/grammar/lesson/${lessonTopic.code}$`));
  const exercises = (await startedExercises(started)).filter(
    (exercise) => exercise.kind !== "own_sentence",
  );

  await expect(stepHeading(page, grammar.step.examples)).toBeVisible();
  await button(page, grammar.lesson.next).click();
  await expect(stepHeading(page, grammar.step.rule)).toBeVisible();
  const label = grammar.origin[lessonTopic.origin as keyof typeof grammar.origin];
  await expect(page.getByText(label, { exact: true })).toBeVisible();
  await button(page, grammar.lesson.next).click();
  await expect(stepHeading(page, grammar.step.practice)).toBeVisible();

  for (const [index, exercise] of exercises.entries()) {
    const counter = fill(grammar.practice.counter, {
      current: index + 1,
      total: exercises.length,
    });
    if (index === 2) {
      await page.reload();
      await expect(stepHeading(page, grammar.step.practice)).toBeVisible();
    }
    await expect(page.getByText(counter, { exact: true })).toBeVisible();
    await expect(
      exerciseBox(page).getByText(grammar.origin[exercise.origin], { exact: true }),
    ).toBeVisible();
    await answerWrongly(page, exercise);
    await button(exerciseBox(page), grammar.lesson.next).click();
  }

  await expect(stepHeading(page, grammar.step.use)).toBeVisible();
  const own = exerciseBox(page).first();
  await own
    .getByRole("textbox", { name: grammar.exercise.ownLabel })
    .fill("My brother plays football very well.");
  const sent = answerTo(page, "POST", /\/grammar\/sessions\/[^/]+\/answers$/);
  await button(own, grammar.exercise.checkOwn).click();
  expect((await sent).ok()).toBe(true);
  // No AI is configured: the lesson is finished without waiting for a comment.
  await button(page, grammar.use.skip).click();
  await expect(stepHeading(page, grammar.step.wrap_up)).toBeVisible();
  await expect.poll(() => stateOfToday(page, "grammar_lesson")).toBe("done");
}

async function listenWithAGuide(page: Page): Promise<void> {
  await button(runBar(page), home.bar.continue).click();
  await expect(stepHeading(page, guided.step.keywords)).toBeVisible();
  await expect(page).toHaveURL(/\/listening\/guided\?session=/);
  await button(page, guided.next).click();

  await expect(stepHeading(page, guided.step.listen)).toBeVisible();
  await button(page, guided.listen.start).click();
  await expect(page).toHaveURL(/\/practice\//);
  await submitExam(page);
  await expect(page).toHaveURL(/\/attempts\/[^/]+\/result$/, { timeout: GRADING_MS });
  await link(page, home.bar.guided).click();
  await expect(button(page, guided.next)).toBeVisible({ timeout: GRADING_MS });
  await button(page, guided.next).click();

  await expect(stepHeading(page, guided.step.diagnose)).toBeVisible();
  await button(page, guided.next).click();
  await expect(stepHeading(page, guided.step.fix)).toBeVisible();
  await button(page, guided.next).click();
  await expect(stepHeading(page, guided.step.wrap_up)).toBeVisible();
  await button(page, guided.wrap.finish).click();
  await expect(
    page.getByRole("heading", { name: guided.finished.title, exact: true }),
  ).toBeFocused();
}

async function finishedDay(page: Page): Promise<void> {
  await expect(runBar(page).getByText(home.bar.finished, { exact: true })).toBeVisible();
  await link(runBar(page), home.bar.home).click();
  await expect(page.getByText(home.today.done, { exact: true })).toBeVisible();
  const { items } = await todaysSession(page);
  expect(items.map((item) => item.state)).toEqual(["done", "done", "done"]);
}

async function repeatedErrorIsListed(page: Page): Promise<void> {
  await menu(page, "Grammar").click();
  await expect(page).toHaveURL(/\/grammar\/today$/);
  const card = page.getByRole("main").locator("li", { hasText: grammar.today.kind.repeated_error });
  await expect(card).toHaveCount(1);
  await expect(
    card.getByRole("heading", {
      name: new RegExp(`^(${lessonTopic.title.en}|${lessonTopic.title.vi})$`),
    }),
  ).toBeVisible();
  const reason = fill(grammar.reason.REPEATED_ERROR, {
    error_code: `(${lessonTopic.error_codes.join("|")})`,
    count: "([3-9]|\\d{2,})",
    days: "\\d+",
  });
  await expect(card.getByText(new RegExp(`^${reason}$`))).toBeVisible();
}

async function openGame(page: Page, topic: string, game: string): Promise<void> {
  const card = page
    .getByRole("main")
    .locator("li", { has: page.getByText(topic, { exact: true }) });
  await card.getByRole("link", { name: new RegExp(`^${game}: `) }).click();
}

/** Plays a whole round; `answer` leaves the exercise on screen answered. */
async function playRound(
  page: Page,
  exercises: Exercise[],
  answer: (exercise: Exercise, index: number) => Promise<void>,
): Promise<void> {
  expect(exercises.length).toBeGreaterThanOrEqual(4);
  for (const [index, exercise] of exercises.entries()) {
    const progress = fill(grammar.game.progress, { current: index + 1, total: exercises.length });
    await expect(page.getByText(progress, { exact: true })).toBeVisible();
    await answer(exercise, index);
    const next = index === exercises.length - 1 ? grammar.game.result : grammar.lesson.next;
    await button(exerciseBox(page), next).click();
  }
  await expect(page.getByRole("heading", { name: grammar.game.end, exact: true })).toBeVisible();
}

async function expectScore(page: Page, right: number, total: number): Promise<void> {
  const score = fill(grammar.game.score, { right, total });
  await expect(page.getByText(score, { exact: true })).toBeVisible();
}

async function answerRightly(page: Page, exercise: Exercise): Promise<void> {
  const key = gameTopic.exercises.find(
    (own) => own.kind === exercise.kind && own.text === exercise.text,
  );
  expect(key, String(exercise.text)).toBeDefined();
  const box = exerciseBox(page);
  await box.getByRole("textbox").fill(key?.accepted[0] ?? "");
  await button(box, grammar.exercise.check).click();
  await expect(box.getByText(grammar.exercise.correct, { exact: true })).toBeVisible();
}

/** F08-R09: one round of each game, then the map and today must not have moved. */
async function playBothGames(page: Page): Promise<void> {
  await page.getByRole("tab", { name: grammar.tab.topics, exact: true }).click();
  const starting = answerTo(page, "POST", /^\/api\/v1\/grammar\/sessions$/);
  await openGame(page, gameTopic.code, grammar.game.fixError);
  const toFix = await startedExercises(starting);
  await playRound(page, toFix, (exercise, index) =>
    index === 0 ? answerRightly(page, exercise) : answerWrongly(page, exercise),
  );
  await expectScore(page, 1, toFix.length);

  const next = answerTo(page, "POST", /^\/api\/v1\/grammar\/sessions$/);
  await link(page, grammar.game.other.buildSentence).click();
  const toBuild = await startedExercises(next);
  await playRound(page, toBuild, (exercise) => answerWrongly(page, exercise));
  await expectScore(page, 0, toBuild.length);
  await link(page, grammar.game.backToTopics).click();

  const topics = listField(await getJson(page, "/api/v1/grammar/topics"), "items");
  expect(topics.find((topic) => topic["code"] === gameTopic.code)?.["mastery"]).toBe("not_started");
  const today = listField(await getJson(page, "/api/v1/grammar/today"), "items");
  expect(today.map((item) => item["topic_code"])).not.toContain(gameTopic.code);

  await openGame(page, SMALL_TOPIC, grammar.game.fixError);
  await expect(page.getByText(grammar.game.notEnough, { exact: true })).toBeVisible();
  await expect(link(page, grammar.game.toLesson)).toHaveAttribute(
    "href",
    `/grammar/lesson/${SMALL_TOPIC}`,
  );
}

/** F10-R07: what is chosen on one device is there on the next. */
async function settingsFollowToASecondDevice(
  page: Page,
  browser: Browser,
  watcher: Watcher,
): Promise<void> {
  const choice = (on: Page, group: string, name: string) =>
    on.getByRole("group", { name: group }).getByRole("radio", { name, exact: true });
  const chosen = (on: Page) => [
    choice(on, settings.fields.font_scale, "115%"),
    choice(on, settings.fields.explain_lang, settings.explain.en),
  ];
  await page.getByRole("banner").getByRole("link", { name: "Account", exact: true }).click();
  await page
    .getByRole("main")
    .getByRole("link", { name: account.settingsLink, exact: true })
    .click();
  for (const radio of chosen(page)) {
    await expect(radio).not.toBeChecked();
    const saved = answerTo(page, "PATCH", /^\/api\/v1\/me\/settings$/);
    await radio.check();
    expect((await saved).status()).toBe(200);
    await expect(page.getByText(settings.saved, { exact: true })).toBeVisible();
  }

  const second = await newEnglishContext(browser, page.context());
  try {
    const other = await second.newPage();
    watcher.watch(other, ALLOWED);
    await other.goto("/settings");
    for (const radio of chosen(other)) {
      await expect(radio).toBeChecked();
    }
  } finally {
    await second.close();
  }
}

test("f10_r02_new_learner_runs_the_whole_day_then_plays_and_changes_settings", async ({
  browser,
  page,
  watcher,
}) => {
  test.setTimeout(RUN_TIMEOUT_MS);
  // Close to local midnight the study day would change under the run.
  const wait = msUntilSafeStart(new Date());
  await new Promise((resolve) => setTimeout(resolve, wait));
  watcher.watch(page, ALLOWED);

  await startSignedIn(page);
  await firstRun(page);
  await proposedDay(page);
  await makeOneWordDue(page);
  await turnGamesOff(page);
  await makeWordsGrammarListening(page);

  // From here the learner moves with the app's own buttons and links.
  await reviewWords(page);
  await studyTheLesson(page);
  await listenWithAGuide(page);
  await finishedDay(page);

  await repeatedErrorIsListed(page);
  await playBothGames(page);
  await settingsFollowToASecondDevice(page, browser, watcher);
});
