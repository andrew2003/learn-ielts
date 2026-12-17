import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import {
  EMPTY_PROGRESS,
  cardId,
  deckId,
  makeCard,
  makeDeck,
  makeDeckItem,
} from "../../test/fake-vocabulary";
import { en, heading, open, setHidden, signedIn } from "../../test/vocab-harness";

afterEach(() => {
  setHidden(false);
});

const button = (name: string) => screen.getByRole("button", { name });
const dialog = () => within(screen.getByRole("dialog"));
const box = (name: string) => screen.getByRole("checkbox", { name });
const deckPath = (n: number) => `/vocabulary/decks/${deckId(n)}`;
const calls = (gateway: ReturnType<typeof signedIn>) => gateway.vocabulary.deckCalls;

describe("f07_r01_decks_are_made_filled_and_added", () => {
  test("f07_r14_a_new_deck_is_private", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    open("/vocabulary/decks", gateway);
    expect(await screen.findByText(en("decks.empty"))).toBeVisible();
    expect(screen.getByRole("link", { name: en("decks.addWords") })).toHaveAttribute(
      "href",
      "/vocabulary/words",
    );
    await user.click(button(en("decks.new")));
    expect(dialog().queryByText(en("decks.contributeNote"))).not.toBeInTheDocument();
    await user.selectOptions(dialog().getByLabelText(en("decks.visibility")), "contribute");
    expect(dialog().getByText(en("decks.contributeNote"))).toBeVisible();
    await user.selectOptions(dialog().getByLabelText(en("decks.visibility")), "private");
    await user.type(dialog().getByLabelText(en("decks.name")), "Travel{Enter}");
    expect(await screen.findByRole("link", { name: "Travel" })).toBeVisible();
    expect(calls(gateway)).toMatchObject([
      { method: "POST", body: { title: "Travel", visibility: "private" } },
    ]);
  });

  test("a retry of the same deck sends the same key; a limit is explained", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.script("POST /api/v1/decks", "network", {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "title", code: "DECK_LIMIT" }],
    });
    open("/vocabulary/decks", gateway);
    await user.click(await screen.findByRole("button", { name: en("decks.new") }));
    await user.type(dialog().getByLabelText(en("decks.name")), "Travel");
    await user.click(dialog().getByRole("button", { name: en("decks.create") }));
    expect(await dialog().findByText(en("decks.error.other"))).toBeVisible();
    await user.click(dialog().getByRole("button", { name: en("decks.create") }));
    expect(await dialog().findByText(en("decks.error.DECK_LIMIT"))).toBeVisible();
    const keys = gateway.calls.filter((call) => call.method === "POST").map((call) => call.key);
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBe(keys[1]);
  });

  test("the list shows kind, counts and visibility, twenty at a time", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.decks = [
      makeDeck(1, { kind: "system", title: "Academic" }, [makeDeckItem(1)]),
      ...Array.from({ length: 20 }, (_, i) => makeDeck(i + 2)),
    ];
    open("/vocabulary/decks", gateway);
    const first = (await screen.findByRole("link", { name: "Academic" })).closest("li");
    expect(first).toHaveTextContent(en("decks.kind.system"));
    expect(first).toHaveTextContent(en("decks.counts", { words: 1, mine: 0 }));
    expect(screen.queryByRole("link", { name: "Deck 21" })).not.toBeInTheDocument();
    await user.click(button(en("list.more")));
    expect(await screen.findByRole("link", { name: "Deck 21" })).toBeVisible();
  });

  test("add all and add selected", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.decks = [
      makeDeck(1, { kind: "system" }, [
        makeDeckItem(1),
        makeDeckItem(2),
        makeDeckItem(3, { card_id: cardId(3) }),
      ]),
    ];
    open(deckPath(1), gateway);
    await screen.findByText("deck meaning 1");
    expect(
      screen.getByRole("link", { name: en("decks.inMyCardsOf", { word: "deckword3" }) }),
    ).toHaveAttribute("href", `/vocabulary/words/${cardId(3)}`);
    for (const name of ["decks.edit", "decks.delete", "decks.remove", "decks.addFromWords"]) {
      expect(screen.queryByRole("button", { name: en(name) })).not.toBeInTheDocument();
    }
    expect(button(en("decks.addSelected"))).toBeDisabled();
    await user.click(box("deckword1"));
    await user.click(button(en("decks.addSelected")));
    expect(await screen.findByText(en("decks.added", { added: 1, had: 0 }))).toBeVisible();
    await waitFor(() => {
      expect(screen.getByText(en("decks.added", { added: 1, had: 0 }))).toHaveFocus();
    });
    await user.click(button(en("decks.addAll")));
    expect(await screen.findByText(en("decks.added", { added: 1, had: 2 }))).toBeVisible();
    expect(calls(gateway).map((call) => call.body)).toEqual([
      { item_ids: [makeDeckItem(1).item_id] },
      {},
    ]);
  });

  test("an own deck is filled from my words, trimmed, renamed and deleted", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.cards = [makeCard(1), makeCard(2)];
    gateway.vocabulary.decks = [makeDeck(1)];
    open(deckPath(1), gateway);
    expect(await screen.findByText(en("decks.noWords"))).toBeVisible();

    await user.click(button(en("decks.addFromWords")));
    await user.click(await dialog().findByRole("checkbox", { name: "word2" }));
    await user.click(dialog().getByRole("button", { name: en("decks.addChosen", { count: 1 }) }));
    await user.click(await screen.findByRole("checkbox", { name: "word2" }));
    await user.click(button(en("decks.remove")));
    expect(await screen.findByText(en("decks.noWords"))).toBeVisible();
    await waitFor(() => {
      expect(screen.getByText(en("decks.removed", { count: 1 }))).toHaveFocus();
    });

    await user.click(button(en("decks.edit")));
    await user.clear(dialog().getByLabelText(en("decks.name")));
    await user.type(dialog().getByLabelText(en("decks.name")), "Museums{Enter}");
    expect(await heading("Museums")).toBeVisible();

    await user.click(button(en("decks.delete")));
    expect(dialog().getByText(en("decks.deleteText"))).toBeVisible();
    await user.click(dialog().getByRole("button", { name: en("decks.deleteConfirm") }));
    expect(await screen.findByText(en("decks.empty"))).toBeVisible();
    expect(calls(gateway).map((call) => [call.method, call.body])).toEqual([
      ["PATCH", { add_card_ids: [cardId(2)] }],
      ["PATCH", { remove_item_ids: [expect.any(String)] }],
      ["PATCH", { title: "Museums" }],
      ["DELETE", {}],
    ]);
  });

  test.each([
    ["DECK_FULL", "add_card_ids"],
    ["UNKNOWN_CARD", "add_card_ids"],
  ])("%s is explained in the dialog", async (code, field) => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.cards = [makeCard(1)];
    gateway.vocabulary.decks = [makeDeck(1)];
    gateway.script(`PATCH /api/v1/decks/${deckId(1)}`, {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field, code }],
    });
    open(deckPath(1), gateway);
    await user.click(await screen.findByRole("button", { name: en("decks.addFromWords") }));
    await user.click(await dialog().findByRole("checkbox", { name: "word1" }));
    await user.click(dialog().getByRole("button", { name: en("decks.addChosen", { count: 1 }) }));
    expect(await dialog().findByText(en(`decks.error.${code}`))).toBeVisible();
  });

  test("UNKNOWN_ITEM reloads the deck, and a deck that is gone is not found", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.decks = [makeDeck(1, {}, [makeDeckItem(1)])];
    gateway.script(`PATCH /api/v1/decks/${deckId(1)}`, {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "remove_item_ids", code: "UNKNOWN_ITEM" }],
    });
    open(deckPath(1), gateway);
    await user.click(await screen.findByRole("checkbox", { name: "deckword1" }));
    const reads = () => gateway.count(`GET /api/v1/decks/${deckId(1)}`);
    const before = reads();
    await user.click(button(en("decks.remove")));
    expect(await screen.findByText(en("decks.error.UNKNOWN_ITEM"))).toBeVisible();
    await waitFor(() => {
      expect(reads()).toBeGreaterThan(before);
    });
    gateway.vocabulary.decks = [];
    expect(box("deckword1")).toBeChecked();
    await user.click(button(en("decks.addSelected")));
    expect(await screen.findByText(en("decks.notFound"))).toBeVisible();
    expect(screen.getByRole("link", { name: en("decks.toList") })).toHaveAttribute(
      "href",
      "/vocabulary/decks",
    );
  });

  test("renaming a deck deleted elsewhere says not found", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.decks = [makeDeck(1)];
    open(deckPath(1), gateway);
    await user.click(await screen.findByRole("button", { name: en("decks.edit") }));
    gateway.vocabulary.decks = [];
    await user.type(dialog().getByLabelText(en("decks.name")), " two{Enter}");
    expect(await screen.findByText(en("decks.notFound"))).toBeVisible();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  test("adding to a deck deleted elsewhere says not found", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.cards = [makeCard(1)];
    gateway.vocabulary.decks = [makeDeck(1)];
    open(deckPath(1), gateway);
    await user.click(await screen.findByRole("button", { name: en("decks.addFromWords") }));
    await user.click(await dialog().findByRole("checkbox", { name: "word1" }));
    gateway.vocabulary.decks = [];
    await user.click(dialog().getByRole("button", { name: en("decks.addChosen", { count: 1 }) }));
    expect(await screen.findByText(en("decks.notFound"))).toBeVisible();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  test("a failed second page of a deck says so and can be tried again", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.decks = [
      makeDeck(
        1,
        {},
        Array.from({ length: 51 }, (_, i) => makeDeckItem(i + 1)),
      ),
    ];
    open(deckPath(1), gateway);
    await screen.findByRole("checkbox", { name: "deckword1" });
    gateway.script(`GET /api/v1/decks/${deckId(1)}`, "network");
    await user.click(button(en("list.more")));
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(box("deckword1")).toBeVisible();
    await user.click(within(screen.getByRole("alert")).getByRole("button"));
    await waitFor(() => {
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });
    await user.click(button(en("list.more")));
    expect(await screen.findByRole("checkbox", { name: "deckword51" })).toBeVisible();
  });

  test("a failed second page of my words says so in the picker", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.cards = Array.from({ length: 21 }, (_, i) => makeCard(i + 1));
    gateway.vocabulary.decks = [makeDeck(1)];
    open(deckPath(1), gateway);
    await user.click(await screen.findByRole("button", { name: en("decks.addFromWords") }));
    await dialog().findByRole("checkbox", { name: "word1" });
    gateway.script("GET /api/v1/cards", "network");
    await user.click(dialog().getByRole("button", { name: en("list.more") }));
    expect(await dialog().findByRole("alert")).toBeVisible();
    await user.click(within(dialog().getByRole("alert")).getByRole("button"));
    await waitFor(() => {
      expect(dialog().queryByRole("alert")).not.toBeInTheDocument();
    });
    expect(dialog().getByRole("checkbox", { name: "word1" })).toBeVisible();
  });

  test("another learner's deck is not found", async () => {
    open(deckPath(9));
    expect(await screen.findByText(en("decks.notFound"))).toBeVisible();
  });
});

test("f07_r01_an_exam_hides_deck_words: on the deck page", async () => {
  const gateway = signedIn();
  gateway.vocabulary.decks = [makeDeck(1, {}, [makeDeckItem(1)])];
  open(deckPath(1), gateway);
  await screen.findByText("deck meaning 1");
  const exam = { status: 409, code: "EXAM_IN_PROGRESS" };
  gateway.script("GET /api/v1/reviews/queue", exam);
  gateway.script(`GET /api/v1/decks/${deckId(1)}`, exam);
  act(() => {
    setHidden(true);
    setHidden(false);
  });
  expect(await screen.findByText(en("lock.title"))).toBeVisible();
  expect(screen.queryByText("deck meaning 1")).not.toBeInTheDocument();
  expect(screen.queryByText("deckword1")).not.toBeInTheDocument();
});

describe("f07_r13_statistics_say_when_data_is_too_small", () => {
  const progress = {
    states: { new: 2, learning: 3, review: 4, known: 5, suspended: 1 },
    retention_30d: { reviews: 12, rate: null },
    by_memory: [
      { memory: "read" as const, due_count: 4, reviews_30d: 40, rate: 0.9 },
      { memory: "listen" as const, due_count: 1, reviews_30d: 3, rate: null },
    ],
    read_not_heard_count: 6,
    weak_topics: [{ topic: "technology", reviews: 31, rate: 0.5 }],
    forecast: Array.from({ length: 14 }, (_, i) => ({
      date: `2026-12-${String(18 + i).padStart(2, "0")}`,
      due_count: i,
    })),
  };

  test("numbers, missing rates and fourteen days", async () => {
    const gateway = signedIn();
    gateway.vocabulary.progress = progress;
    const { container } = open("/vocabulary/stats", gateway);
    expect(await screen.findByText(en("stats.state.review", { count: 4 }))).toBeVisible();
    expect(screen.getAllByText(en("stats.tooFew"), { exact: false }).length).toBe(2);
    expect(screen.queryByText(/(^|\D)0%/)).not.toBeInTheDocument();
    expect(screen.getByText("90%", { exact: false })).toBeVisible();
    expect(screen.getByText(en("stats.readNotHeard", { count: 6 }))).toBeVisible();
    expect(screen.getByText("Technology", { exact: false })).toBeVisible();
    const forecast = screen.getByRole("list", { name: en("stats.forecast") });
    expect(within(forecast).getAllByRole("listitem")).toHaveLength(14);
    expect(await violationsIn(container)).toEqual([]);
  });

  test("nothing saved yet suggests adding words", async () => {
    const gateway = signedIn();
    gateway.vocabulary.progress = EMPTY_PROGRESS;
    open("/vocabulary/stats", gateway);
    expect(await screen.findByText(en("stats.empty"))).toBeVisible();
    expect(screen.getByRole("link", { name: en("decks.addWords") })).toHaveAttribute(
      "href",
      "/vocabulary/words",
    );
  });
});

test.each([
  ["the deck list", "/vocabulary/decks", "Deck 1"],
  ["a deck", deckPath(1), "deck meaning 1"],
])("a11y: %s", async (_name, path, text) => {
  const gateway = signedIn();
  gateway.vocabulary.decks = [makeDeck(1, {}, [makeDeckItem(1)])];
  const { container } = open(path, gateway);
  await screen.findByText(text);
  expect(await violationsIn(container)).toEqual([]);
});
