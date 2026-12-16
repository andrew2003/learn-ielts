import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../test/a11y";
import { DEFAULT_ME } from "../../test/fake-gateway";
import { EXAMPLE_LOOKUP, cardId, makeItem, makeSoundItem } from "../../test/fake-vocabulary";
import { en, freshAudio, game, heading, open, setHidden, signedIn } from "../../test/vocab-harness";
import { outboxKey } from "./outbox";

const SYNC = "POST /api/v1/sync/reviews";
const QUEUE = "GET /api/v1/reviews/queue";
const exam = { status: 409, code: "EXAM_IN_PROGRESS" };
const notServed = { status: 404, code: "NOT_FOUND" };

const stored = () =>
  JSON.parse(localStorage.getItem(outboxKey(DEFAULT_ME.id)) ?? "[]") as Record<string, unknown>[];
const card = (name: string) => heading(name);
const rate = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name}`) });

afterEach(() => {
  vi.useRealTimers();
  setHidden(false);
});

function withItems(...items: ReturnType<typeof makeItem>[]) {
  const gateway = signedIn();
  gateway.vocabulary.queue = items;
  return gateway;
}

describe("today", () => {
  test("f07_r03_today_shows_counts_and_an_empty_day", async () => {
    const gateway = withItems(makeItem(1), makeItem(2), makeItem(3, { is_new: true }));
    gateway.vocabulary.spreadDays = 2;
    const view = open("/vocabulary", gateway);
    expect(await screen.findByText(en("today.cards", { count: 3 }))).toBeVisible();
    expect(screen.getByText(en("today.minutes", { count: 9 }))).toBeVisible();
    expect(screen.getByText(en("today.spread", { count: 2 }))).toBeVisible();
    expect(screen.getByRole("link", { name: en("today.start") })).toBeVisible();
    view.unmount();

    open("/vocabulary/today");
    expect(await screen.findByText(en("today.empty"))).toBeVisible();
    expect(
      within(screen.getByRole("tabpanel")).getAllByRole("button", { name: en("add.button") }),
    ).toHaveLength(1);
    expect(screen.queryByRole("link", { name: en("today.start") })).not.toBeInTheDocument();
  });

  test("the games switch decides what the queue is asked for", async () => {
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1));
    open("/vocabulary/today", gateway);
    await user.click(await screen.findByRole("checkbox", { name: en("today.games") }));
    await waitFor(() => {
      expect(gateway.count(QUEUE)).toBeGreaterThan(1);
    });
    expect(JSON.parse(localStorage.getItem("learn-ielts:vocab-prefs:v1") ?? "{}")).toEqual({
      games: false,
      timer: true,
    });
  });
});

describe("session", () => {
  test("f07_r09_a_session_is_done_with_the_keyboard", async () => {
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1), makeItem(2, { is_new: true }));
    open("/vocabulary/review", gateway);
    const first = await card("word1");
    await waitFor(() => {
      expect(first).toHaveFocus();
    });
    expect(screen.getByText(en("session.progress", { current: 1, total: 2 }))).toBeVisible();
    await user.keyboard(" ");
    await waitFor(() => {
      expect(screen.getByRole("heading", { name: en("session.answer") })).toHaveFocus();
    });
    expect(screen.getByText("meaning 1")).toBeVisible();
    await user.keyboard("3");
    await card("word2");
    expect(screen.getByText(en("session.new"))).toBeVisible();
    await user.keyboard("{Enter}");
    await user.keyboard("1");
    // The forgotten card comes back once more.
    await card("word2");
    await user.keyboard(" ");
    await user.keyboard("3");
    const end = await heading(en("end.title"));
    await waitFor(() => {
      expect(end).toHaveFocus();
    });
    expect(screen.getByText(en("end.reviewed", { count: 2 }))).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(3);
    });
    const ops = gateway.vocabulary.sentOps;
    expect(ops).toMatchObject([
      { card_id: cardId(1), memory: "read", game: "flashcard", rating: "good" },
      { card_id: cardId(2), memory: "read", game: "flashcard", rating: "again" },
      { card_id: cardId(2), memory: "read", game: "flashcard", rating: "good" },
    ]);
    expect(new Set(ops.map((op) => op.op_id)).size).toBe(3);
    expect(await screen.findByText(en("end.done"))).toBeVisible();
  });

  test("the four buttons say when the card comes back", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-12-17T01:00:00Z"));
    const user = userEvent.setup();
    open("/vocabulary/review", withItems(makeItem(1)));
    await card("word1");
    await user.click(screen.getByRole("button", { name: en("session.show") }));
    expect(rate(en("rating.again"))).toHaveTextContent("in 10 minutes");
    expect(rate(en("rating.hard"))).toHaveTextContent("in 2 hours");
    expect(rate(en("rating.good"))).toHaveTextContent("in 3 days");
    expect(rate(en("rating.easy"))).toHaveTextContent("in 9 days");
  });

  test("f07_r09_one_rating_per_card", async () => {
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1), makeItem(2));
    open("/vocabulary/review", gateway);
    await card("word1");
    await user.keyboard("1");
    expect(stored()).toHaveLength(0);
    expect(gateway.vocabulary.sentOps).toHaveLength(0);
    await user.keyboard(" ");
    await user.keyboard("{3>3/}");
    await card("word2");
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    await user.keyboard("3");
    expect(gateway.vocabulary.sentOps).toHaveLength(1);
  });

  test("shortcuts off: the keys do nothing and focus goes to the button", async () => {
    localStorage.setItem("learn-ielts.prefs.v1", JSON.stringify({ shortcuts: false }));
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1));
    open("/vocabulary/review", gateway);
    await card("word1");
    const show = screen.getByRole("button", { name: en("session.show") });
    await waitFor(() => {
      expect(show).toHaveFocus();
    });
    await user.click(show);
    await user.keyboard("3");
    expect(gateway.vocabulary.sentOps).toHaveLength(0);
    expect(screen.queryByText(en("session.keys"))).not.toBeInTheDocument();
  });

  test("f07_r03_forgot_returns_and_undo_takes_back", async () => {
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1));
    open("/vocabulary/review", gateway);
    await card("word1");
    await user.keyboard(" ");
    expect(rate(en("rating.good"))).toHaveTextContent(/in /);
    await user.keyboard("1");
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    await user.keyboard(" ");
    expect(rate(en("rating.good"))).not.toHaveTextContent(/in /);
    await user.keyboard("1");
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(2);
    });
    await user.keyboard(" ");
    await user.keyboard("1");
    // Two more times at most.
    expect(await heading(en("end.title"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("session.undo") }));
    expect(await heading(en("session.answer"))).toBeVisible();
    expect(screen.getByRole("heading", { name: "word1" })).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(4);
    });
    const ops = gateway.vocabulary.sentOps;
    expect(ops[3]).toMatchObject({ undo_op_id: ops[2]?.op_id });
    expect(screen.queryByRole("button", { name: en("session.undo") })).not.toBeInTheDocument();
  });

  test("f13_r01_reviews_survive_a_failed_send", async () => {
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1), makeItem(2));
    gateway.script(
      SYNC,
      "network",
      notServed,
      { status: 500, code: "INTERNAL" },
      { status: 401, code: "UNAUTHENTICATED" },
      notServed,
    );
    const view = open("/vocabulary/review", gateway);
    await card("word1");
    await user.keyboard(" ");
    await user.keyboard("3");
    await card("word2");
    await waitFor(() => {
      expect(gateway.count(SYNC)).toBe(1);
    });
    expect(stored()).toHaveLength(1);
    view.unmount();

    for (let attempt = 0; attempt < 3; attempt += 1) {
      const again = open("/vocabulary/today", gateway);
      expect(await screen.findByText(en("outbox.waiting", { count: 1 }))).toBeVisible();
      // The reviewed card is not offered again.
      expect(await screen.findByText(en("today.cards", { count: 1 }))).toBeVisible();
      expect(stored()).toHaveLength(1);
      again.unmount();
    }
    open("/vocabulary/today", gateway);
    await waitFor(() => {
      expect(stored()).toHaveLength(0);
    });
    expect(gateway.vocabulary.sentOps).toHaveLength(1);
    expect(screen.queryByText(en("outbox.waiting", { count: 1 }))).not.toBeInTheDocument();
  });

  test("a waiting review can be sent again with the button", async () => {
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1), makeItem(2));
    gateway.script(SYNC, notServed, notServed, notServed);
    open("/vocabulary/review", gateway);
    await card("word1");
    await user.keyboard(" ");
    await user.keyboard("3");
    await card("word2");
    await user.keyboard(" ");
    await user.keyboard("3");
    await heading(en("end.title"));
    await user.click(await screen.findByRole("button", { name: en("outbox.retry") }));
    await waitFor(() => {
      expect(stored()).toHaveLength(0);
    });
  });

  test("f13_r01_one_learner_never_sends_another_learners_reviews", async () => {
    localStorage.setItem(
      outboxKey(DEFAULT_ME.id),
      JSON.stringify([
        {
          op_id: "0192f3c0-0000-7000-8000-000000000001",
          card_id: cardId(1),
          memory: "read",
          game: "flashcard",
          rating: "good",
          elapsed_ms: 1,
          reviewed_at: "2026-12-17T01:00:00Z",
        },
      ]),
    );
    const gateway = withItems(makeItem(1));
    gateway.me = { ...DEFAULT_ME, id: "0192f3c0-0000-7000-8000-000000000002" };
    open("/vocabulary/today", gateway);
    expect(await screen.findByText(en("today.cards", { count: 1 }))).toBeVisible();
    expect(gateway.count(SYNC)).toBe(0);
    expect(stored()).toHaveLength(1);
  });

  test("f07_r08_listen_cards_hide_the_word_until_the_answer", async () => {
    const user = userEvent.setup();
    const audio = freshAudio();
    const sound = { audio_uk_url: "https://media.example.test/a.mp3" };
    const gateway = withItems(
      makeItem(1, { memory: "listen" }, sound),
      makeItem(2, { memory: "listen" }),
      makeItem(3, { memory: "listen" }, sound),
      makeItem(4, { game: "type_by_ear" }),
      makeItem(5, { memory: "use" }),
    );
    open("/vocabulary/review", gateway);
    await heading(en("session.recall"));
    expect(screen.queryByText("word1")).not.toBeInTheDocument();
    expect(audio.elements.at(-1)?.src).toBe(sound.audio_uk_url);
    expect(audio.elements.at(-1)?.paused).toBe(false);
    await user.click(screen.getByRole("button", { name: en("audio.play") }));
    await user.click(screen.getByRole("button", { name: en("session.show") }));
    expect(await heading("word1")).toBeVisible();
    await user.keyboard("3");

    // Without audio the word is shown.
    expect(await card("word2")).toBeVisible();
    await user.keyboard(" ");
    await user.keyboard("3");

    await heading(en("session.recall"));
    act(() => {
      audio.elements.at(-1)?.emit("error");
    });
    expect(await card("word3")).toBeVisible();
    await user.keyboard(" ");
    await user.keyboard("3");

    expect(await card("word4")).toBeVisible();
    await user.keyboard(" ");
    await user.keyboard("3");

    expect(await heading(en("session.recallUse"))).toBeVisible();
    expect(screen.getByText("meaning 5")).toBeVisible();
    expect(screen.queryByText("word5")).not.toBeInTheDocument();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(4);
    });
    expect(gateway.vocabulary.sentOps[3]).toMatchObject({ game: "flashcard" });
  });

  test("only a listening card plays by itself", async () => {
    const user = userEvent.setup();
    const audio = freshAudio();
    const sound = { audio_uk_url: "https://media.example.test/a.mp3" };
    open("/vocabulary/review", withItems(makeItem(1, {}, sound)));
    await card("word1");
    await user.keyboard(" ");
    const element = audio.elements.at(-1);
    expect(element?.paused).toBe(true);
    await user.keyboard("r");
    expect(element?.paused).toBe(false);
  });

  test("the back shows the details and labels what AI wrote", async () => {
    const user = userEvent.setup();
    const gateway = withItems(
      makeItem(
        1,
        {},
        {
          ipa_uk: "wɜːd",
          sentence: "A word in a sentence.",
          meaning: { vi: null, en: "a unit of language" },
          ai_fields: ["meaning_en", "ipa_uk"],
          image_url: "https://media.example.test/w.png",
        },
      ),
      makeItem(2, {}, { meaning: { vi: null, en: null } }),
    );
    open("/vocabulary/review", gateway);
    await card("word1");
    await user.keyboard(" ");
    expect(await screen.findByText("A word in a sentence.")).toBeVisible();
    expect(screen.getAllByText("AI")).toHaveLength(2);
    expect(
      screen.getByRole("img", { name: en("session.imageAlt", { word: "word1" }) }),
    ).toBeVisible();
    await user.keyboard("3");
    await card("word2");
    await user.keyboard(" ");
    expect(await screen.findByText(en("noMeaning"))).toBeVisible();
    expect(screen.getByRole("link", { name: en("session.openCard") })).toHaveAttribute(
      "href",
      `/vocabulary/words/${cardId(2)}`,
    );
  });

  test("f07_r01_exam_lock_removes_words_from_the_screen", async () => {
    const gateway = withItems(makeItem(1));
    gateway.script(QUEUE, exam);
    const view = open("/vocabulary/review", gateway);
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByText("word1")).not.toBeInTheDocument();
    view.unmount();

    // An exam opened while a session is running: the words leave the page on return.
    open("/vocabulary/review", gateway);
    await card("word1");
    gateway.script(QUEUE, exam);
    act(() => {
      setHidden(true);
      setHidden(false);
    });
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByText("word1")).not.toBeInTheDocument();
  });

  const openAddDialog = async (user: ReturnType<typeof userEvent.setup>) => {
    const banner = screen.getByRole("banner");
    await user.click(within(banner).getByRole("button", { name: en("add.button") }));
    return screen.findByRole("dialog", { name: en("add.title") });
  };

  test("f07_r01_exam_lock_found_by_the_header_dialog_ends_the_session_view", async () => {
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1));
    open("/vocabulary/review", gateway);
    await card("word1");
    const dialog = await openAddDialog(user);
    gateway.script("GET /api/v1/dictionary/lookup", exam);
    await user.type(within(dialog).getByRole("textbox", { name: en("add.word") }), "x{Enter}");
    expect(await within(dialog).findByText(en("lock.title"))).toBeVisible();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(screen.getByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByText("word1")).not.toBeInTheDocument();
  });

  test("f07_r01_exam_lock_found_behind_the_dialog_empties_the_dialog", async () => {
    const user = userEvent.setup();
    const gateway = withItems(makeItem(1));
    gateway.vocabulary.lookups.set("curator", EXAMPLE_LOOKUP);
    open("/vocabulary/review", gateway);
    await card("word1");
    const dialog = await openAddDialog(user);
    await user.type(
      within(dialog).getByRole("textbox", { name: en("add.word") }),
      "curator{Enter}",
    );
    await within(dialog).findByRole("radio", { name: /museum/ });
    gateway.script(QUEUE, exam);
    act(() => {
      setHidden(true);
      setHidden(false);
    });
    expect(await within(dialog).findByText(en("lock.title"))).toBeVisible();
    expect(within(dialog).queryByText(/museum/)).not.toBeInTheDocument();
  });

  test("returning to the page does not replace the running session", async () => {
    const gateway = withItems(makeItem(1));
    open("/vocabulary/review", gateway);
    await card("word1");
    gateway.vocabulary.queue = [makeItem(2)];
    act(() => {
      setHidden(true);
      setHidden(false);
    });
    await waitFor(() => {
      expect(gateway.count(QUEUE)).toBeGreaterThan(1);
    });
    expect(screen.getByRole("heading", { name: "word1" })).toBeVisible();
  });

  test("f07_r04_vocabulary_screens_are_accessible_in_both_languages", async () => {
    const user = userEvent.setup();
    const sound = makeSoundItem(2);
    const gateway = withItems(makeItem(1), sound);
    const today = open("/vocabulary/today", gateway);
    await screen.findByText(en("today.cards", { count: 2 }));
    expect(await violationsIn(today.container)).toEqual([]);
    today.unmount();

    const session = open("/vocabulary/review", gateway);
    await card("word1");
    expect(await violationsIn(session.container)).toEqual([]);
    await user.keyboard(" ");
    expect(await violationsIn(session.container)).toEqual([]);
    await user.keyboard("3");
    await screen.findByRole("group", { name: game("catch.choices") });
    expect(await violationsIn(session.container)).toEqual([]);
  });
});
