import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { makeGameItem, makeItem } from "../../test/fake-vocabulary";
import { en, game, heading, open, setHidden, signedIn } from "../../test/vocab-harness";

afterEach(() => {
  setHidden(false);
});

const synonymTurn = (n: number) =>
  makeItem(n, { game: "synonym_pairs", synonyms: [`syn${String(n)}`] });

const button = (word: string) => screen.getByRole("button", { name: new RegExp(` ${word}$`) });
/** The number or letter written on a button of the board. */
const keyOf = (word: string) => button(word).textContent.trim().split(" ")[0] ?? "";

async function pair(user: ReturnType<typeof userEvent.setup>, n: number, m = n) {
  await user.keyboard(keyOf(`word${String(n)}`));
  await user.keyboard(keyOf(`syn${String(m)}`));
}

const board = () => heading(game("pairs.title"));

test("f07_r04_pairs_are_played_with_the_keyboard", async () => {
  const user = userEvent.setup();
  const gateway = signedIn();
  gateway.vocabulary.queue = [1, 2, 3, 4, 5, 6].map(synonymTurn);
  open("/vocabulary/review", gateway);
  await board();
  await user.keyboard(keyOf("word1"));
  expect(button("word1")).toHaveAttribute("aria-pressed", "true");
  await user.keyboard("{Escape}");
  expect(button("word1")).toHaveAttribute("aria-pressed", "false");

  await pair(user, 1, 2);
  expect(
    screen.getByText(game("pairs.wrong", { word: "word1", synonym: "syn2" })),
  ).toBeInTheDocument();
  await pair(user, 2);
  expect(
    screen.getByText(game("pairs.right", { word: "word2", synonym: "syn2" })),
  ).toBeInTheDocument();
  expect(button("word2")).toBeDisabled();
  expect(button("syn2")).toBeDisabled();
  for (const n of [1, 3, 4, 5, 6]) {
    await pair(user, n);
  }
  await waitFor(() => {
    expect(screen.getByRole("button", { name: game("result.next") })).toHaveFocus();
  });
  await waitFor(() => {
    expect(gateway.vocabulary.sentOps).toHaveLength(6);
  });
  expect(gateway.vocabulary.sentOps.map((op) => "rating" in op && op.rating)).toEqual([
    "good",
    "again",
    "good",
    "good",
    "good",
    "good",
  ]);
  expect(gateway.vocabulary.sentOps[0]).toMatchObject({ game: "synonym_pairs" });
});

describe("f07_r04_a_session_gathers_synonym_turns", () => {
  test("one board, then the rest, and a forgotten word comes back as a card", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [
      synonymTurn(1),
      makeItem(9),
      synonymTurn(2),
      synonymTurn(3),
      synonymTurn(4),
    ];
    open("/vocabulary/review", gateway);
    await board();
    expect(screen.getByText(en("session.progress", { current: 1, total: 5 }))).toBeVisible();
    await pair(user, 1, 2);
    await pair(user, 1);
    expect(screen.getByText(en("session.progress", { current: 2, total: 6 }))).toBeVisible();
    for (const n of [2, 3, 4]) {
      await pair(user, n);
    }
    await user.click(screen.getByRole("button", { name: game("result.next") }));
    await heading("word9");
    expect(screen.getByText(en("session.progress", { current: 5, total: 6 }))).toBeVisible();
    await user.keyboard(" ");
    await user.keyboard("3");
    await heading("word1");
  });

  test("two synonym turns are flashcards", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [synonymTurn(1), synonymTurn(2)];
    open("/vocabulary/review", gateway);
    await heading("word1");
    await user.keyboard(" ");
    await user.keyboard("3");
    await heading("word2");
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({ game: "flashcard" });
  });

  test("a card left over follows the board as a flashcard", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [
      makeItem(7, { game: "synonym_pairs", synonyms: [] }),
      synonymTurn(1),
      synonymTurn(2),
      synonymTurn(3),
    ];
    open("/vocabulary/review", gateway);
    await board();
    for (const n of [1, 2, 3]) {
      await pair(user, n);
    }
    await user.click(screen.getByRole("button", { name: game("result.next") }));
    await heading("word7");
  });
});

const items = (n: number) =>
  Array.from({ length: n }, (_, i) =>
    makeGameItem(i + 1, { memory: "read", choices: [], synonyms: [`syn${String(i + 1)}`] }),
  );

test("a round is played board after board", async () => {
  const user = userEvent.setup();
  const gateway = signedIn();
  gateway.vocabulary.round = items(7);
  open("/vocabulary/play/synonym_pairs", gateway);
  await board();
  expect(screen.getByText(game("pairs.board", { current: 1, total: 2 }))).toBeVisible();
  for (const n of [1, 2, 3, 4]) {
    await pair(user, n);
  }
  await user.click(screen.getByRole("button", { name: game("result.next") }));
  await screen.findByText(game("pairs.board", { current: 2, total: 2 }));
  await pair(user, 5, 6);
  for (const n of [5, 6, 7]) {
    await pair(user, n);
  }
  await user.click(screen.getByRole("button", { name: game("result.next") }));
  expect(await screen.findByText(en("round.score", { right: 6, total: 7 }))).toBeVisible();
  expect(gateway.calls.find((call) => call.path.endsWith("/rounds"))?.body).toEqual({ size: 12 });
  await waitFor(() => {
    expect(gateway.vocabulary.sentOps).toHaveLength(7);
  });
});

test("a round without enough different synonyms says so", async () => {
  const gateway = signedIn();
  gateway.vocabulary.round = items(2);
  open("/vocabulary/play/synonym_pairs", gateway);
  expect(await screen.findByText(en("round.noPairs"))).toBeVisible();
});

test("f07_r01_an_exam_hides_deck_words: on return to a board", async () => {
  const gateway = signedIn();
  gateway.vocabulary.round = items(3);
  open("/vocabulary/play/synonym_pairs", gateway);
  await board();
  gateway.script("GET /api/v1/reviews/queue", { status: 409, code: "EXAM_IN_PROGRESS" });
  act(() => {
    setHidden(true);
    setHidden(false);
  });
  expect(await screen.findByText(en("lock.title"))).toBeVisible();
  expect(screen.queryByRole("button", { name: /word1$/ })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /syn1$/ })).not.toBeInTheDocument();
});

describe("f07_r04_each_round_says_what_is_missing", () => {
  test.each(["catch_sound", "type_by_ear", "synonym_pairs", "patch_sentence", "collocation_match"])(
    "%s",
    async (kind) => {
      open(`/vocabulary/play/${kind}`);
      expect(await screen.findByText(en(`round.tooFew.${kind}`))).toBeVisible();
      expect(screen.getByRole("heading", { level: 1, name: en(`play.${kind}`) })).toBeVisible();
    },
  );

  test("Today links the five games", async () => {
    const gateway = signedIn();
    gateway.vocabulary.queue = [makeItem(1)];
    open("/vocabulary/today", gateway);
    for (const kind of [
      "catch_sound",
      "type_by_ear",
      "synonym_pairs",
      "patch_sentence",
      "collocation_match",
    ]) {
      expect(await screen.findByRole("link", { name: en(`play.${kind}`) })).toHaveAttribute(
        "href",
        `/vocabulary/play/${kind}`,
      );
    }
  });
});

test("a11y: a board", async () => {
  const gateway = signedIn();
  gateway.vocabulary.queue = [1, 2, 3].map(synonymTurn);
  const { container } = open("/vocabulary/review", gateway);
  await board();
  expect(await violationsIn(container)).toEqual([]);
});
