import { readFileSync } from "node:fs";
import { join } from "node:path";

import { focusManager } from "@tanstack/react-query";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../test/a11y";
import { EXAMPLE_LOOKUP, cardId, makeCard } from "../../test/fake-vocabulary";
import { en, heading, open, signedIn } from "../../test/vocab-harness";

const CREATE = "POST /api/v1/cards";
const LOOKUP = "GET /api/v1/dictionary/lookup";
const exam = { status: 409, code: "EXAM_IN_PROGRESS" };
const path = (n: number) => `/vocabulary/words/${cardId(n)}`;
const field = (name: string) => en(`card.field.${name}`);

afterEach(() => {
  vi.useRealTimers();
  focusManager.setFocused(undefined);
});

function withCards(...cards: ReturnType<typeof makeCard>[]) {
  const gateway = signedIn();
  gateway.vocabulary.cards = cards;
  return gateway;
}

async function addDialog(user: ReturnType<typeof userEvent.setup>) {
  const banner = await screen.findByRole("banner");
  await user.click(await within(banner).findByRole("button", { name: en("add.button") }));
  return screen.findByRole("dialog", { name: en("add.title") });
}

describe("list", () => {
  test("words are listed, searched, filtered and loaded further", async () => {
    const user = userEvent.setup();
    const cards = Array.from({ length: 22 }, (_, i) => makeCard(i + 1));
    cards[0] = makeCard(1, { needs_check: true, headword: "apple" });
    const gateway = withCards(...cards);
    open("/vocabulary/words", gateway);
    const list = await screen.findByRole("list", { name: en("list.label") });
    expect(within(list).getAllByRole("listitem")).toHaveLength(20);
    expect(within(list).getByText(en("needsCheck"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("list.more") }));
    await waitFor(() => {
      expect(within(list).getAllByRole("listitem")).toHaveLength(22);
    });
    await user.type(screen.getByRole("searchbox", { name: en("list.search") }), "apple");
    await waitFor(() => {
      expect(screen.getAllByRole("link", { name: /apple/ })).toHaveLength(1);
      expect(screen.queryByRole("link", { name: /word2/ })).not.toBeInTheDocument();
    });
    await user.selectOptions(screen.getByRole("combobox", { name: en("list.state") }), "known");
    expect(await screen.findByText(en("list.noMatch"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("list.clear") }));
    expect(await screen.findByRole("link", { name: /word2\b/ })).toBeVisible();
  });

  test("an empty list offers one next step, and an exam hides the words", async () => {
    const view = open("/vocabulary/words");
    expect(await screen.findByText(en("list.empty"))).toBeVisible();
    view.unmount();
    const gateway = withCards(makeCard(1));
    gateway.script("GET /api/v1/cards", exam);
    open("/vocabulary/words", gateway);
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByText("word1")).not.toBeInTheDocument();
  });
});

describe("add", () => {
  test("closing the header dialog gives the focus back to its button", async () => {
    const user = userEvent.setup();
    open("/vocabulary/words");
    await addDialog(user);
    await user.keyboard("{Escape}");
    const banner = screen.getByRole("banner");
    await waitFor(() => {
      expect(within(banner).getByRole("button", { name: en("add.button") })).toHaveFocus();
    });
  });

  test("f07_r01_add_word_with_and_without_a_choice", async () => {
    const user = userEvent.setup();
    const gateway = withCards();
    gateway.vocabulary.lookups.set("curator", EXAMPLE_LOOKUP);
    open("/vocabulary/words", gateway);
    const dialog = await addDialog(user);
    const word = within(dialog).getByRole("textbox", { name: en("add.word") });
    await user.type(word, "curator");
    await user.click(within(dialog).getByRole("button", { name: en("add.lookup") }));
    await user.click(await within(dialog).findByRole("radio", { name: /museum collection/ }));
    expect(within(dialog).getByText("Example Open Dictionary")).toBeVisible();
    expect(within(dialog).getByRole("link", { name: en("add.cambridge") })).toHaveAttribute(
      "rel",
      "noopener noreferrer",
    );
    await user.type(
      within(dialog).getByRole("textbox", { name: en("add.sentence") }),
      "A curator.",
    );
    await user.click(within(dialog).getByRole("checkbox", { name: en("add.useMemory") }));
    await user.click(within(dialog).getByRole("button", { name: en("add.save") }));
    expect(await within(dialog).findByText(en("add.saved"))).toBeVisible();
    expect(gateway.vocabulary.created[0]).toEqual({
      headword: "curator",
      sense_id: EXAMPLE_LOOKUP.entries[0]?.senses[0]?.sense_id,
      context: { sentence: "A curator.", source_kind: "manual" },
      use_memory: true,
    });
    expect(within(dialog).getByRole("link", { name: en("add.openCard") })).toBeVisible();
    // Save is disabled again, so the focus is ready for the next word.
    expect(word).toHaveFocus();

    // Without a lookup, with an own meaning.
    await user.type(word, "gallery");
    await user.type(within(dialog).getByRole("textbox", { name: en("add.meaning") }), "gallery vi");
    await user.click(within(dialog).getByRole("button", { name: en("add.save") }));
    await waitFor(() => {
      expect(gateway.vocabulary.created[1]).toEqual({
        headword: "gallery",
        meaning_vi: "gallery vi",
      });
    });
  });

  test("a failed lookup still saves, a merged word says so, errors keep the text", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1));
    gateway.script(LOOKUP, { status: 503, code: "UNAVAILABLE" });
    gateway.script(CREATE, { status: 500, code: "INTERNAL" });
    open("/vocabulary/words", gateway);
    const dialog = await addDialog(user);
    const word = within(dialog).getByRole("textbox", { name: en("add.word") });
    await user.type(word, "word1");
    await user.click(within(dialog).getByRole("button", { name: en("add.lookup") }));
    expect(await within(dialog).findByText(en("add.lookupFailed"))).toBeVisible();
    await user.click(within(dialog).getByRole("button", { name: en("add.save") }));
    expect(await within(dialog).findByText(en("add.saveFailed"))).toBeVisible();
    expect(word).toHaveValue("word1");
    gateway.vocabulary.mergeInto = cardId(1);
    await user.click(within(dialog).getByRole("button", { name: en("add.save") }));
    expect(await within(dialog).findByText(en("add.merged"))).toBeVisible();
    // The retry of the same body used the same key.
    const keys = gateway.calls.filter((call) => call.method === "POST").map((call) => call.key);
    expect(keys[0]).toBe(keys[1]);
  });

  test("a suggestion is looked up and an unknown sense asks for a new lookup", async () => {
    const user = userEvent.setup();
    const gateway = withCards();
    gateway.vocabulary.lookups.set("curater", {
      query: "curater",
      entries: [],
      suggestions: ["curator"],
      attribution: [],
    });
    gateway.vocabulary.lookups.set("curator", EXAMPLE_LOOKUP);
    gateway.script(CREATE, {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "sense_id", code: "UNKNOWN_SENSE" }],
    });
    open("/vocabulary/words", gateway);
    const dialog = await addDialog(user);
    const word = within(dialog).getByRole("textbox", { name: en("add.word") });
    await user.type(word, "curater{Enter}");
    await user.click(await within(dialog).findByRole("button", { name: "curator" }));
    expect(word).toHaveValue("curator");
    await user.click(await within(dialog).findByRole("radio", { name: /museum/ }));
    await user.click(within(dialog).getByRole("button", { name: en("add.save") }));
    expect(await within(dialog).findByText(en("add.lookupAgain"))).toBeVisible();
    expect(within(dialog).queryByRole("radio")).not.toBeInTheDocument();
    expect(word).toHaveValue("curator");
  });

  test("an exam locks the add form and the meanings it showed", async () => {
    const user = userEvent.setup();
    const gateway = withCards();
    gateway.vocabulary.lookups.set("curator", EXAMPLE_LOOKUP);
    open("/vocabulary/words", gateway);
    const dialog = await addDialog(user);
    await user.type(
      within(dialog).getByRole("textbox", { name: en("add.word") }),
      "curator{Enter}",
    );
    await within(dialog).findByRole("radio", { name: /museum/ });
    gateway.script(CREATE, exam);
    await user.click(within(dialog).getByRole("button", { name: en("add.save") }));
    expect(await within(dialog).findByText(en("lock.title"))).toBeVisible();
    expect(within(dialog).queryByText(/museum/)).not.toBeInTheDocument();
  });

  test("f07_r01_exam_lock_found_by_the_header_dialog_empties_the_list", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1));
    open("/vocabulary/words", gateway);
    await screen.findByRole("list", { name: en("list.label") });
    const dialog = await addDialog(user);
    gateway.script(LOOKUP, exam);
    await user.type(within(dialog).getByRole("textbox", { name: en("add.word") }), "x{Enter}");
    expect(await within(dialog).findByText(en("lock.title"))).toBeVisible();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(screen.getByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByText("word1")).not.toBeInTheDocument();
    expect(screen.queryByText("meaning 1")).not.toBeInTheDocument();
  });
});

describe("card page", () => {
  test("f07_r07_edit_keeps_typed_text_on_conflict", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1));
    open(path(1), gateway);
    await heading("word1");
    await user.click(
      screen.getByRole("button", { name: en("card.edit", { field: field("note") }) }),
    );
    const note = screen.getByRole("textbox", { name: field("note") });
    await user.type(note, "my note");
    gateway.vocabulary.conflictNext = "note";
    await user.click(screen.getByRole("button", { name: en("card.save") }));
    expect(await screen.findByText(en("card.conflict"))).toBeVisible();
    expect(screen.getByRole("textbox", { name: field("note") })).toHaveValue("my note");
    await user.click(screen.getByRole("button", { name: en("card.save") }));
    await waitFor(() => {
      expect(screen.queryByRole("textbox", { name: field("note") })).not.toBeInTheDocument();
    });
    expect(
      screen.getByRole("button", { name: en("card.edit", { field: field("note") }) }),
    ).toHaveFocus();
    expect(gateway.vocabulary.edits).toEqual([
      [{ field: "note", base_revision: 0, value: "my note" }],
      [{ field: "note", base_revision: 1, value: "my note" }],
    ]);
    await user.click(
      screen.getByRole("button", { name: en("card.restore", { field: field("note") }) }),
    );
    await waitFor(() => {
      expect(gateway.vocabulary.edits[2]).toEqual([
        { field: "note", base_revision: 2, restore_previous: true },
      ]);
    });
  });

  test("f07_r07_edit_sends_the_revision_it_was_made_from", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1));
    open(path(1), gateway);
    await heading("word1");
    const name = field("meaning_en");
    await user.click(screen.getByRole("button", { name: en("card.edit", { field: name }) }));
    const box = screen.getByRole("textbox", { name });
    await user.clear(box);
    await user.type(box, "mine");

    // Another device saves the field, and the card is read again on return to the tab.
    const target = gateway.vocabulary.cards[0];
    const info = target?.fields.find((item) => item.field === "meaning_en");
    if (target === undefined || info === undefined) {
      throw new Error("no card");
    }
    target.meaning.en = "theirs";
    info.revision = 9;
    act(() => {
      focusManager.setFocused(false);
      focusManager.setFocused(true);
    });
    expect(await screen.findByText("theirs")).toBeVisible();

    await user.click(screen.getByRole("button", { name: en("card.save") }));
    expect(await screen.findByText(en("card.conflict"))).toBeVisible();
    expect(box).toHaveValue("mine");
    expect(target.meaning.en).toBe("theirs");
    await user.click(screen.getByRole("button", { name: en("card.save") }));
    await waitFor(() => {
      expect(target.meaning.en).toBe("mine");
    });
    expect(gateway.vocabulary.edits).toEqual([
      [{ field: "meaning_en", base_revision: 2, value: "mine" }],
      [{ field: "meaning_en", base_revision: 9, value: "mine" }],
    ]);
  });

  test("lists and empty values are sent as the contract wants", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1, { topic: "education" }));
    open(path(1), gateway);
    await heading("word1");
    await user.click(
      screen.getByRole("button", { name: en("card.edit", { field: field("word_family") }) }),
    );
    await user.type(
      screen.getByRole("textbox", { name: field("word_family") }),
      " curate {Enter}{Enter}curation",
    );
    await user.click(screen.getByRole("button", { name: en("card.save") }));
    await waitFor(() => {
      expect(gateway.vocabulary.edits[0]).toEqual([
        { field: "word_family", base_revision: 0, value: ["curate", "curation"] },
      ]);
    });
    await user.click(
      await screen.findByRole("button", { name: en("card.edit", { field: field("topic") }) }),
    );
    await user.selectOptions(screen.getByRole("combobox", { name: field("topic") }), "");
    await user.click(screen.getByRole("button", { name: en("card.save") }));
    await waitFor(() => {
      expect(gateway.vocabulary.edits[1]).toEqual([
        { field: "topic", base_revision: 0, value: null },
      ]);
    });
  });

  test("state and the use memory are set", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1));
    open(path(1), gateway);
    await heading("word1");
    await user.selectOptions(screen.getByRole("combobox", { name: en("card.state") }), "known");
    await user.click(screen.getByRole("checkbox", { name: en("card.useMemory") }));
    await waitFor(() => {
      expect(gateway.vocabulary.stateCalls).toEqual([{ state: "known" }, { use_memory: true }]);
    });
  });

  test("f07_r02_cambridge_is_only_a_link", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1, { headword: "Look After" }));
    open(path(1), gateway);
    await heading("Look After");
    const link = screen.getByRole("link", { name: en("card.cambridge") });
    expect(link).toHaveAttribute(
      "href",
      "https://dictionary.cambridge.org/dictionary/english/look-after",
    );
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");
    const box = screen.getByRole("checkbox", { name: en("card.checked") });
    await user.click(box);
    await waitFor(() => {
      expect(box).toBeChecked();
    });
    expect(screen.getByText(/17/, { selector: ".vocab-muted" })).toBeVisible();
    await user.click(box);
    await waitFor(() => {
      expect(box).not.toBeChecked();
    });
    expect(gateway.calls.every((call) => !call.path.includes("cambridge.org"))).toBe(true);
    // Dictionary text is credited.
    expect(screen.getByRole("link", { name: /CMU Pronouncing/ })).toBeVisible();
  });

  test("f07_r01_ai_fill_is_followed_and_delete_can_be_undone", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTime(ms) });
    const gateway = withCards(makeCard(1, { autofill: "pending" }));
    open(path(1), gateway);
    expect(await screen.findByText(en("card.filling"))).toBeVisible();
    const target = gateway.vocabulary.cards[0];
    if (target === undefined) {
      throw new Error("no card");
    }
    target.autofill = "failed";
    await act(() => vi.advanceTimersByTimeAsync(3100));
    expect(await screen.findByText(en("card.fillFailed"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("card.fillRetry") }));
    expect(await screen.findByText(en("card.filling"))).toBeVisible();
    target.autofill = "idle";
    target.note = "filled by ai";
    await act(() => vi.advanceTimersByTimeAsync(3100));
    expect(await screen.findByText("filled by ai")).toBeVisible();

    // Changed elsewhere: not deleted, loaded again.
    target.revision = 4;
    await user.click(screen.getByRole("button", { name: en("card.delete") }));
    await user.click(screen.getByRole("button", { name: en("card.deleteConfirm") }));
    expect(await screen.findByText(en("card.editedElsewhere"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("card.delete") }));
    await user.click(screen.getByRole("button", { name: en("card.deleteConfirm") }));
    expect(await screen.findByText(en("list.deleted", { word: "word1" }))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("list.undo") }));
    expect(await screen.findByText(en("list.restored"))).toBeVisible();
    expect(await screen.findByRole("link", { name: /word1/ })).toBeVisible();
  });

  test("f07_r01_field_errors_are_read_from_errors", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1));
    gateway.script(`POST /api/v1/cards/${cardId(1)}/restore`, {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "card_id", code: "DUPLICATE" }],
    });
    open(path(1), gateway);
    await user.click(await screen.findByRole("button", { name: en("card.delete") }));
    await user.click(screen.getByRole("button", { name: en("card.deleteConfirm") }));
    await user.click(await screen.findByRole("button", { name: en("list.undo") }));
    expect(await screen.findByText(en("list.restoreDuplicate"))).toBeVisible();
  });

  test("f07_r01_a_slow_read_still_shows_the_filled_card", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = withCards(makeCard(1, { autofill: "pending" }));
    open(path(1), gateway);
    await screen.findByText(en("card.filling"));
    const target = gateway.vocabulary.cards[0];
    if (target === undefined) {
      throw new Error("no card");
    }
    target.autofill = "idle";
    target.note = "filled by ai";
    // Every read now takes longer than the time between two reads.
    gateway.delayMs = 4000;
    await act(() => vi.advanceTimersByTimeAsync(20_000));
    expect(screen.getByText("filled by ai")).toBeVisible();
  });

  test("polling stops after two minutes", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = withCards(makeCard(1, { autofill: "pending" }));
    open(path(1), gateway);
    await screen.findByText(en("card.filling"));
    await act(() => vi.advanceTimersByTimeAsync(130_000));
    expect(await screen.findByText(en("card.stillFilling"))).toBeVisible();
    const seen = gateway.count(`GET /api/v1/cards/${cardId(1)}`);
    await act(() => vi.advanceTimersByTimeAsync(20_000));
    expect(gateway.count(`GET /api/v1/cards/${cardId(1)}`)).toBe(seen);
  });

  test("a missing card and an exam show no word", async () => {
    const view = open(path(9));
    expect(await screen.findByText(en("card.notFound"))).toBeVisible();
    view.unmount();
    const gateway = withCards(makeCard(1));
    gateway.script(`GET /api/v1/cards/${cardId(1)}`, exam);
    open(path(1), gateway);
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByText("word1")).not.toBeInTheDocument();
  });

  test("an exam that opens before an edit removes the card from the page", async () => {
    const user = userEvent.setup();
    const gateway = withCards(makeCard(1));
    open(path(1), gateway);
    await heading("word1");
    gateway.script(`POST /api/v1/cards/${cardId(1)}/state`, exam);
    await user.click(screen.getByRole("checkbox", { name: en("card.useMemory") }));
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByText("word1")).not.toBeInTheDocument();
    expect(screen.queryByText("meaning 1")).not.toBeInTheDocument();
  });

  test("the stand-alone links are tall enough to tap", async () => {
    const css = readFileSync(join(__dirname, "vocab.css"), "utf8");
    expect(css).toMatch(/\.vocab-tap \{[^}]*min-height: var\(--tap-target\);/);
    const gateway = withCards(makeCard(1));
    const list = open("/vocabulary/words", gateway);
    expect(await screen.findByRole("link", { name: "word1" })).toHaveClass("vocab-tap");
    list.unmount();
    open(path(1), gateway);
    await heading("word1");
    for (const name of [en("card.cambridge"), en("toWords")]) {
      expect(screen.getByRole("link", { name })).toHaveClass("vocab-tap");
    }
  });

  test("the list and the card are accessible", async () => {
    const gateway = withCards(makeCard(1));
    const list = open("/vocabulary/words", gateway);
    await screen.findByRole("list", { name: en("list.label") });
    expect(await violationsIn(list.container)).toEqual([]);
    list.unmount();
    const card = open(path(1), gateway);
    await heading("word1");
    expect(await violationsIn(card.container)).toEqual([]);
  });
});
