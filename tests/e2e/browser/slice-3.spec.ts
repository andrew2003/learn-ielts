import { randomUUID } from "node:crypto";

import type { Page, Request, Response } from "@playwright/test";

import words from "../../fixtures/vocabulary-e2e.json" with { type: "json" };
import { askForCode, expect, finishSignIn, test } from "../src/browser";
import { AFTER_OWN_SUBMIT, DIAGNOSIS_QUEUE_PENDING } from "../src/failures";
import { fixtureAnswers } from "../src/fixture";
import { asRecord, listField, textField } from "../src/json";
import {
  TrafficLog,
  passSoundCheck,
  startExam,
  submitExam,
  typeAnswer,
  waitForSynced,
} from "../src/room";
import { seedFixtureTest } from "../src/seed";
import { addDays, dueOn, msUntilSafeStart, noonOf, studyDay } from "../src/study-day";
import { games, library, room, vocab } from "../src/ui-text";

const RUN_TIMEOUT_MS = 12 * 60_000;
const BACKGROUND_MS = 60_000;
const LOCK_MS = 8_000;
/** One row is already saved by hand and one word is too long, so eight of the ten are new. */
const OWN_WORDS = [
  "harbour",
  "lantern",
  "meadow",
  "orchard",
  "pebble",
  "thimble",
  "walnut",
  "compass",
];
const PRACTICE_WORD = "Parking";
const SYSTEM_DECK = "CEFR B1 (01)";
const MEMORIES = ["read", "listen"] as const;

type Rating = "again" | "hard" | "good" | "easy";
type Game = "flashcard" | "catch_sound";
type Headers = Record<string, string>;

interface Card {
  id: string;
  headword: string;
}

const fill = (text: string, values: Record<string, string | number>) =>
  Object.entries(values).reduce(
    (done, [name, value]) => done.replace(`{{${name}}}`, String(value)),
    text,
  );

async function getJson(page: Page, path: string): Promise<Record<string, unknown>> {
  const reply = await page.request.get(path);
  expect(reply.status(), path).toBe(200);
  return asRecord(await reply.json(), path);
}

/** A write through the signed-in browser: the headers of one the page made, with a new key. */
async function post(
  page: Page,
  headers: Headers,
  path: string,
  data: unknown,
  status = 200,
): Promise<Record<string, unknown>> {
  const reply = await page.request.post(path, {
    headers: { ...headers, "idempotency-key": randomUUID() },
    data: data as object,
  });
  expect(reply.status(), `${path} ${await reply.text()}`).toBe(status);
  return asRecord(await reply.json(), path);
}

const answerTo = (page: Page, method: string, path: RegExp): Promise<Response> =>
  page.waitForResponse(
    (response) =>
      response.request().method() === method && path.test(new URL(response.url()).pathname),
  );

async function myCards(page: Page): Promise<Card[]> {
  const list = await getJson(page, "/api/v1/cards?limit=50");
  return listField(list, "items").map((item) => ({
    id: textField(item, "id"),
    headword: textField(item, "headword"),
  }));
}

function cardOf(cards: Card[], headword: string): Card {
  const found = cards.filter((card) => card.headword.toLowerCase() === headword.toLowerCase());
  expect(found, `cards of "${headword}"`).toHaveLength(1);
  return found[0] as Card;
}

/** "Add a word": look it up, take the first meaning, give the sentence, save. */
async function addTypedWord(page: Page): Promise<Request> {
  await page.goto("/vocabulary/words");
  await page.getByRole("button", { name: vocab.add.button, exact: true }).first().click();
  const dialog = page.getByRole("dialog", { name: vocab.add.title });
  await dialog.getByRole("textbox", { name: vocab.add.word, exact: true }).fill("cat");
  await dialog.getByRole("button", { name: vocab.add.lookup, exact: true }).click();
  await dialog.getByRole("radio").first().check();
  await dialog
    .getByRole("textbox", { name: vocab.add.sentence, exact: true })
    .fill("The cat sat by the door.");
  const saving = answerTo(page, "POST", /^\/api\/v1\/cards$/);
  await dialog.getByRole("button", { name: vocab.add.save, exact: true }).click();
  const saved = await saving;
  expect(saved.status()).toBe(201);
  await expect(dialog.getByText(vocab.add.saved, { exact: true })).toBeVisible();
  return saved.request();
}

/** The row of "cat" repeats the saved card only with that card's own meaning (one card a meaning). */
async function importList(page: Page): Promise<void> {
  const [saved] = listField(await getJson(page, "/api/v1/cards?q=cat"), "items");
  const catMeaning = textField(saved?.["meaning"], "vi");
  await page.goto("/vocabulary/words");
  await page.getByRole("link", { name: vocab.import.button, exact: true }).click();
  const rows = [
    ...OWN_WORDS.map((word) => `${word} - ${words.importMeaningPrefix} ${word}`),
    `cat - ${catMeaning}`,
    `${"a".repeat(101)} - ${words.tooLongRowMeaning}`,
  ];
  await page.getByRole("textbox", { name: vocab.import.text }).fill(rows.join("\n"));
  await page.getByRole("button", { name: vocab.import.preview, exact: true }).click();
  const counts = fill(vocab.import.counts, { created: 8, dup: 1, error: 1 });
  await expect(page.getByText(counts, { exact: true })).toBeVisible();
  await page.getByRole("button", { name: /^Save \d+ words$/ }).click();
  await expect(page.getByText(/^Saved\. New: 8,/)).toBeVisible();
}

/** A click in the middle of a word of the question text, as a learner looks a word up. */
async function clickPromptWord(page: Page, word: string): Promise<void> {
  const prompt = page.locator("[data-prompt]").filter({ hasText: word }).first();
  await prompt.scrollIntoViewIfNeeded();
  const point = await prompt.evaluate((root, wanted) => {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
      const at = (node.textContent ?? "").indexOf(wanted);
      if (at >= 0) {
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + wanted.length);
        const box = range.getBoundingClientRect();
        return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
      }
    }
    return null;
  }, word);
  expect(point, word).not.toBeNull();
  await page.mouse.click(point?.x ?? 0, point?.y ?? 0);
}

async function saveFromPractice(page: Page, testId: string): Promise<void> {
  await page.goto(`/library/tests/${testId}`);
  const section = page.getByRole("list", { name: library.sections.list }).getByRole("listitem");
  await section.getByRole("button", { name: library.sections.practice, exact: true }).click();
  await page
    .getByRole("dialog", { name: library.practiceStart.title })
    .getByRole("button", { name: library.practiceStart.confirm, exact: true })
    .click();
  await expect(page).toHaveURL(/\/(exam|practice)\/[0-9a-f-]{36}/, { timeout: BACKGROUND_MS });
  const start = page.getByRole("button", { name: room.start.button, exact: true });
  const lookUp = page.getByRole("button", { name: room.tools.lookup, exact: true });
  await expect(start.or(lookUp)).toBeVisible({ timeout: BACKGROUND_MS });
  if (await start.isVisible()) {
    await start.click();
  }
  await expect(lookUp).toBeVisible({ timeout: BACKGROUND_MS });
  await clickPromptWord(page, PRACTICE_WORD);
  const dialog = page.getByRole("dialog", { name: vocab.lookup.title });
  await expect(dialog.getByRole("textbox", { name: vocab.add.word, exact: true })).toHaveValue(
    PRACTICE_WORD,
  );
  await dialog.getByRole("button", { name: vocab.add.save, exact: true }).click();
  await expect(dialog.getByText(vocab.add.saved, { exact: true })).toBeVisible();
}

/** Ticks the first two words of the system list and answers them in the order of the list. */
async function addFromSystemDeck(page: Page): Promise<[string, string]> {
  await page.goto("/vocabulary/decks");
  await page.getByRole("link", { name: SYSTEM_DECK, exact: true }).click();
  const boxes = page.getByRole("list", { name: vocab.decks.words }).getByRole("checkbox");
  await expect(boxes.nth(1)).toBeVisible();
  const words: string[] = [];
  for (const index of [0, 1]) {
    const box = boxes.nth(index);
    words.push(
      await box.evaluate((input) =>
        ((input as HTMLInputElement).labels?.[0]?.textContent ?? "").trim(),
      ),
    );
    await box.check();
  }
  await page.getByRole("button", { name: vocab.decks.addSelected, exact: true }).click();
  const added = fill(vocab.decks.added, { added: 2, had: 0 });
  await expect(page.getByRole("status").filter({ hasText: added })).toBeVisible();
  return [words[0] as string, words[1] as string];
}

/** An open exam locks meanings; the wrong spelling of question 2 then becomes a card. */
async function addFromExamMistake(page: Page, testId: string, headers: Headers): Promise<string> {
  await page.goto(`/library/tests/${testId}`);
  const attemptId = await startExam(page);
  await passSoundCheck(page);
  // `learning` keeps its "is an exam open" answer for 5 seconds, so the lock may come that late.
  await expect
    .poll(async () => (await page.request.get("/api/v1/cards")).status(), { timeout: LOCK_MS })
    .toBe(409);
  for (const path of [
    "/api/v1/cards",
    "/api/v1/reviews/queue",
    "/api/v1/dictionary/lookup?q=cat",
  ]) {
    const reply = await page.request.get(path);
    expect(reply.status(), path).toBe(409);
    expect(asRecord(await reply.json(), path)["code"], path).toBe("EXAM_IN_PROGRESS");
  }
  const traffic = new TrafficLog();
  traffic.attach(page);
  const savedBefore = traffic.savedCalls;
  await typeAnswer(page, 2, "watercolours");
  await waitForSynced(page, traffic, savedBefore);
  await submitExam(page);
  await expect(page).toHaveURL(new RegExp(`/attempts/${attemptId}/result$`), {
    timeout: BACKGROUND_MS,
  });

  const diagnoses = `/api/v1/attempts/${attemptId}/diagnoses`;
  let questionId = "";
  await expect
    .poll(
      async () => {
        const reply = await page.request.get(diagnoses);
        if (reply.status() !== 200) {
          return reply.status();
        }
        const queue = listField(await reply.json(), "queue");
        const second = queue.find((item) => item["number"] === 2);
        questionId = second === undefined ? "" : textField(second, "question_id");
        return questionId === "" ? "question 2 is not in the queue" : "found";
      },
      { timeout: BACKGROUND_MS },
    )
    .toBe("found");
  await post(
    page,
    headers,
    `${diagnoses}/${questionId}`,
    {
      replays: 0,
      speed: 1,
      keyword_checks: [],
      guessed: false,
      op_id: randomUUID(),
      final_cause: "SPELLING",
      duration_ms: 1000,
    },
    201,
  );
  const correct = fixtureAnswers().get(2)?.variants[0] ?? "";
  await expect
    .poll(async () => (await myCards(page)).map((card) => card.headword), {
      timeout: BACKGROUND_MS,
    })
    .toContain(correct);
  return correct;
}

interface Review {
  card: Card;
  rating: Rating;
  at: string;
  game?: Game;
}

/** The items of one review of both memories of a card. */
function itemsOf({ card, rating, at, game = "flashcard" }: Review) {
  return MEMORIES.map((memory) => ({
    op_id: randomUUID(),
    card_id: card.id,
    memory,
    game,
    rating,
    elapsed_ms: 1500,
    reviewed_at: at,
  }));
}

const stateKey = (cardId: string, memory: string) => `${cardId}:${memory}`;

/** Sends a batch and records the date the server gives to every memory it touched. */
async function sync(
  page: Page,
  headers: Headers,
  items: unknown[],
  dates: Map<string, number>,
): Promise<Record<string, unknown>> {
  const result = await post(page, headers, "/api/v1/sync/reviews", { items });
  expect(result["rejected"]).toEqual([]);
  for (const state of listField(result, "states")) {
    const key = stateKey(textField(state, "card_id"), textField(state, "memory"));
    dates.set(key, Date.parse(textField(state, "due_at")));
  }
  return result;
}

function dueOf(dates: Map<string, number>, card: Card): number {
  const [read, listen] = MEMORIES.map((memory) => dates.get(stateKey(card.id, memory)));
  expect(read, card.headword).toBeDefined();
  expect(listen, card.headword).toBe(read);
  return read as number;
}

function expectDue(dates: Map<string, number>, cards: Card[], due: string): void {
  for (const card of cards) {
    expect(new Date(dueOf(dates, card)).toISOString(), card.headword).toBe(
      new Date(due).toISOString(),
    );
  }
}

async function reviewThreeDays(page: Page, headers: Headers, groups: Groups): Promise<void> {
  const now = new Date();
  const today = studyDay(now);
  const day = (offset: number) => noonOf(addDays(today, offset));
  const { cat, easy, twice, deckFirst, lapsed, fresh, again, choice, mistake, practice } = groups;
  const todayAt = now.toISOString();

  const main = [
    // Sent before the older review of the same card, as a late second device would.
    { card: deckFirst, rating: "good", at: day(-1) },
    { card: cat, rating: "good", at: day(-3) },
    ...easy.map((card) => ({ card, rating: "easy" as const, at: day(-3) })),
    { card: twice, rating: "good", at: day(-3) },
    { card: twice, rating: "good", at: day(-1) },
    { card: lapsed, rating: "good", at: day(-3) },
    { card: lapsed, rating: "again", at: day(-1) },
    { card: fresh, rating: "good", at: todayAt },
    { card: again, rating: "good", at: day(-3) },
    { card: again, rating: "again", at: todayAt },
    { card: choice, rating: "easy", at: day(-3), game: "catch_sound" },
    { card: mistake, rating: "again", at: day(-1) },
    { card: practice, rating: "hard", at: day(-3) },
  ] satisfies Review[];
  const first = main.flatMap(itemsOf);
  const dates = new Map<string, number>();
  await sync(page, headers, first, dates);
  await sync(page, headers, itemsOf({ card: deckFirst, rating: "good", at: day(-3) }), dates);

  const expectSchedule = () => {
    expectDue(dates, [cat], dueOn(addDays(today, -1)));
    expectDue(dates, easy, dueOn(addDays(today, 5)));
    expect(dueOf(dates, twice)).toBeGreaterThan(Date.parse(dueOn(addDays(today, 2))));
    expect(dueOf(dates, deckFirst)).toBe(dueOf(dates, twice));
    expectDue(dates, [lapsed], day(-1));
    expectDue(dates, [fresh], dueOn(addDays(today, 2)));
    expectDue(dates, [again], todayAt);
    expectDue(dates, [choice], dueOn(addDays(today, -1)));
    expectDue(dates, [mistake], day(-1));
    expectDue(dates, [practice], dueOn(addDays(today, -2)));
  };
  expectSchedule();

  const undone = easy[0] as Card;
  const forgot = itemsOf({ card: undone, rating: "again", at: new Date().toISOString() });
  await sync(page, headers, forgot, dates);
  const undo = forgot.map((item) => ({
    op_id: randomUUID(),
    undo_op_id: item.op_id,
    reviewed_at: new Date().toISOString(),
  }));
  await sync(page, headers, undo, dates);
  expectSchedule();

  const before = new Map(dates);
  const repeated = await sync(page, headers, first, dates);
  expect(repeated["applied"]).toEqual([]);
  expect([...(repeated["duplicates"] as string[])].sort()).toEqual(
    first.map((item) => item.op_id).sort(),
  );
  expect(dates).toEqual(before);
  expectSchedule();
}

interface Groups {
  cat: Card;
  easy: Card[];
  twice: Card;
  deckFirst: Card;
  lapsed: Card;
  fresh: Card;
  again: Card;
  choice: Card;
  mistake: Card;
  practice: Card;
  unreviewed: Card;
}

async function expectTodaysQueue(page: Page, groups: Groups): Promise<void> {
  const { cat, lapsed, again, choice, mistake, practice, unreviewed } = groups;
  const queue = await getJson(page, "/api/v1/reviews/queue");
  const items = listField(queue, "items");
  const found = items.map((item) =>
    stateKey(textField(item, "card_id"), textField(item, "memory")),
  );
  const wanted = [cat, lapsed, again, choice, mistake, practice, unreviewed].flatMap((card) =>
    MEMORIES.map((memory) => stateKey(card.id, memory)),
  );
  expect(found.sort()).toEqual(wanted.sort());
  for (const item of items) {
    expect(item["is_new"]).toBe(item["card_id"] === unreviewed.id);
  }
  expect(queue["due_count"]).toBe(12);
  expect(queue["new_count"]).toBe(1);
}

/** The Today tab, then one card rated with the keyboard alone. */
async function reviewOnScreen(page: Page): Promise<void> {
  const asked = answerTo(page, "GET", /^\/api\/v1\/reviews\/queue$/);
  await page.goto("/vocabulary");
  const queue = asRecord(await (await asked).json(), "the queue");
  const count = Number(queue["due_count"]) + Number(queue["new_count"]);
  await expect(page.getByText(fill(vocab.today.cards, { count }), { exact: true })).toBeVisible();
  await page.getByRole("checkbox", { name: vocab.today.games, exact: true }).uncheck();
  await page.getByRole("link", { name: vocab.today.start, exact: true }).click();
  await expect(page.getByRole("button", { name: vocab.session.show, exact: true })).toBeVisible();

  await page.keyboard.press("Space");
  await expect(page.getByRole("group", { name: vocab.session.rate })).toBeVisible();
  const sent = answerTo(page, "POST", /^\/api\/v1\/sync\/reviews$/);
  await page.keyboard.press("3");
  const reply = await sent;
  expect(reply.status()).toBe(200);
  const [review] = listField(reply.request().postDataJSON(), "items");
  expect(review?.["rating"]).toBe("good");
  expect(asRecord(await reply.json(), "the sync")["applied"]).toContain(review?.["op_id"]);

  const left = listField(await getJson(page, "/api/v1/reviews/queue"), "items").map((item) =>
    stateKey(textField(item, "card_id"), textField(item, "memory")),
  );
  expect(left).not.toContain(stateKey(textField(review, "card_id"), textField(review, "memory")));
}

/** Tabs forward until the answer field has the focus. */
async function tabToAnswer(page: Page): Promise<void> {
  const field = page.getByRole("textbox", { name: games.typed.answer, exact: true });
  await expect(field).toBeVisible();
  for (let presses = 0; presses < 3; presses += 1) {
    await page.keyboard.press("Tab");
    if (await field.evaluate((element) => element === document.activeElement)) {
      return;
    }
  }
  await expect(field).toBeFocused();
}

/** F07-R04: the words that are due come into a game, and the whole round is played by keyboard. */
async function playPatchTheSentence(page: Page, due: Card[]): Promise<void> {
  const sent: string[] = [];
  const applied: string[] = [];
  const reading: Promise<void>[] = [];
  page.on("response", (response) => {
    if (new URL(response.url()).pathname === "/api/v1/sync/reviews") {
      reading.push(
        response.json().then((body: unknown) => {
          applied.push(...(asRecord(body, "the sync")["applied"] as string[]));
        }),
      );
      for (const item of listField(response.request().postDataJSON(), "items")) {
        sent.push(textField(item, "op_id"));
      }
    }
  });
  await page.goto("/vocabulary/today");
  const started = answerTo(page, "POST", /^\/api\/v1\/games\/patch_sentence\/rounds$/);
  await page.getByRole("link", { name: vocab.play.patch_sentence, exact: true }).click();
  const items = listField(await (await started).json(), "items");
  const ids = items.map((item) => textField(item, "card_id"));
  for (const card of due) {
    expect(ids, card.headword).toContain(card.id);
  }

  for (const [index, item] of items.entries()) {
    const progress = fill(vocab.round.progress, { current: index + 1, total: items.length });
    await expect(page.getByText(progress, { exact: true })).toBeVisible();
    await tabToAnswer(page);
    await page.keyboard.type(textField(item, "headword"));
    await page.keyboard.press("Enter");
    await expect(page.getByText(games.result.right, { exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: games.result.next, exact: true })).toBeFocused();
    await page.keyboard.press("Enter");
  }

  await expect(page.getByRole("heading", { name: vocab.round.end })).toBeVisible();
  const score = fill(vocab.round.score, { right: items.length, total: items.length });
  await expect(page.getByText(score, { exact: true })).toBeVisible();
  await expect
    .poll(async () => {
      await Promise.all(reading);
      return new Set(applied).size;
    })
    .toBe(items.length);
  expect([...new Set(sent)].sort()).toEqual([...new Set(applied)].sort());
}

test("f07_r01_r03_r04_add_words_review_three_days_and_play", async ({ page, watcher }) => {
  test.setTimeout(RUN_TIMEOUT_MS);
  // The one wait of this run: close to local midnight the study day would change under it.
  const wait = msUntilSafeStart(new Date());
  await new Promise((resolve) => setTimeout(resolve, wait));
  watcher.watch(page, [401, AFTER_OWN_SUBMIT, ...DIAGNOSIS_QUEUE_PENDING]);

  const { code } = await askForCode(page, "slice3");
  await finishSignIn(page, code);
  const me = await getJson(page, "/api/v1/me");

  const created = await addTypedWord(page);
  const headers = await created.allHeaders();
  delete headers["content-length"];
  await importList(page);
  cardOf(await myCards(page), "cat");
  const testId = await seedFixtureTest(textField(me, "id"));
  await saveFromPractice(page, testId);
  const [deckFirstWord, deckSecondWord] = await addFromSystemDeck(page);
  const mistakeWord = await addFromExamMistake(page, testId, headers);

  const cards = await myCards(page);
  expect(cards).toHaveLength(13);
  const own = OWN_WORDS.map((word) => cardOf(cards, word));
  const groups: Groups = {
    cat: cardOf(cards, "cat"),
    easy: own.slice(0, 3),
    twice: own[3] as Card,
    lapsed: own[4] as Card,
    fresh: own[5] as Card,
    again: own[6] as Card,
    choice: own[7] as Card,
    deckFirst: cardOf(cards, deckFirstWord),
    unreviewed: cardOf(cards, deckSecondWord),
    mistake: cardOf(cards, mistakeWord),
    practice: cardOf(cards, PRACTICE_WORD),
  };
  for (const card of cards.filter((other) => other.id !== groups.unreviewed.id)) {
    await post(
      page,
      headers,
      `/api/v1/cards/${card.id}/contexts`,
      { sentence: `I wrote ${card.headword} in my notes.`, source_kind: "manual" },
      201,
    );
  }

  await reviewThreeDays(page, headers, groups);
  await expectTodaysQueue(page, groups);
  await reviewOnScreen(page);
  await playPatchTheSentence(page, [groups.lapsed, groups.mistake]);
});
