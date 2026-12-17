import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../test/a11y";
import { choicesFor, makeItem } from "../../test/fake-vocabulary";
import type { FakeReviewItem } from "../../test/fake-vocabulary";
import { en, freshAudio, game, heading, open, setHidden, signedIn } from "../../test/vocab-harness";

afterEach(() => {
  vi.useRealTimers();
  setHidden(false);
});

const SYNC = "POST /api/v1/sync/reviews";

const byEar = (n: number): FakeReviewItem =>
  makeItem(
    n,
    { memory: "listen", game: "type_by_ear" },
    { headword: "curator", audio_uk_url: `https://media.example.test/${String(n)}.mp3` },
  );

const patch = (n: number, headword: string, sentence: string): FakeReviewItem =>
  makeItem(n, { game: "patch_sentence", choices: choicesFor(headword) }, { headword, sentence });

const phrase = (n: number, face: Record<string, unknown> = {}): FakeReviewItem =>
  makeItem(
    n,
    { memory: "use", game: "collocation_match", choices: choicesFor("make progress") },
    { headword: "progress", ...face },
  );

const field = () => screen.getByRole("textbox", { name: game("typed.answer") });
const rating = (name: string) => screen.getByRole("radio", { name: en(`rating.${name}`) });

function fakeClock() {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  return userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTime(ms) });
}

const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

async function typeAnswer(user: ReturnType<typeof userEvent.setup>, value: string) {
  await waitFor(() => {
    expect(field()).toBeEnabled();
  });
  await user.type(field(), `${value}{Enter}`);
}

describe("f07_r09_a_typed_rating_can_be_changed", () => {
  test("the change is an undo and a new review of the same moment", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [byEar(1), makeItem(2)];
    open("/vocabulary/review", gateway);
    await heading(game("ear.title"));
    await typeAnswer(user, "curatr");
    expect(await screen.findByText(game("result.almost"))).toBeVisible();
    expect(screen.getByText(game("result.typed", { word: "curatr" }))).toBeVisible();
    expect(screen.getByText(game("result.correct", { word: "curator" }))).toBeVisible();
    expect(rating("hard")).toBeChecked();
    expect(screen.getByText(en("session.progress", { current: 1, total: 2 }))).toBeVisible();

    await user.click(rating("good"));
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(3);
    });
    const [first, undo, second] = gateway.vocabulary.sentOps;
    expect(first).toMatchObject({ rating: "hard", game: "type_by_ear" });
    expect(undo).toMatchObject({ undo_op_id: first?.op_id });
    expect(second).toMatchObject({ rating: "good", game: "type_by_ear" });
    expect(second?.op_id).not.toBe(first?.op_id);
    expect(second?.reviewed_at).toBe(first?.reviewed_at);
    expect(second).toHaveProperty(
      "elapsed_ms",
      first !== undefined && "elapsed_ms" in first ? first.elapsed_ms : -1,
    );
    expect(screen.getByText(game("result.countedAs", { rating: en("rating.good") }))).toBeVisible();

    // Forgot adds a retry turn; changing back removes it.
    await user.click(rating("again"));
    expect(screen.getByText(en("session.progress", { current: 1, total: 3 }))).toBeVisible();
    await user.click(rating("easy"));
    expect(screen.getByText(en("session.progress", { current: 1, total: 2 }))).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(7);
    });
    expect(gateway.vocabulary.sentOps[5]).toMatchObject({
      undo_op_id: gateway.vocabulary.sentOps[4]?.op_id,
    });
    expect(screen.queryByRole("button", { name: en("session.undo") })).not.toBeInTheDocument();
  });

  test("offline, everything is kept and sent once in order", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [byEar(1), makeItem(2)];
    open("/vocabulary/review", gateway);
    await heading(game("ear.title"));
    gateway.offline = true;
    await typeAnswer(user, "curator");
    await user.click(rating("good"));
    expect(gateway.vocabulary.sentOps).toHaveLength(0);
    gateway.offline = false;
    act(() => {
      window.dispatchEvent(new Event("online"));
    });
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(3);
    });
    expect(gateway.count(SYNC)).toBe(1);
    const [first, undo, second] = gateway.vocabulary.sentOps;
    expect(first).toMatchObject({ rating: "easy" });
    expect(undo).toMatchObject({ undo_op_id: first?.op_id });
    expect(second).toMatchObject({ rating: "good" });
  });
});

describe("type by ear", () => {
  test("f07_r04_type_by_ear_waits_for_the_sound", async () => {
    const user = userEvent.setup();
    const audio = freshAudio();
    const create = (await import("../import/review/audio-env")).audioEnv;
    const made = create.createAudio;
    create.createAudio = () => {
      const element = made();
      element.play = () => Promise.reject(Object.assign(new Error(), { name: "NotAllowedError" }));
      return element;
    };
    const gateway = signedIn();
    gateway.vocabulary.queue = [byEar(1), byEar(2)];
    open("/vocabulary/review", gateway);
    await heading(game("ear.title"));
    expect(field()).toBeDisabled();
    expect(screen.getByRole("button", { name: game("typed.check") })).toBeDisabled();
    const element = audio.elements.at(-1);
    if (element !== undefined) {
      element.play = () => Promise.resolve();
    }
    await user.click(screen.getByRole("button", { name: game("ear.play") }));
    await typeAnswer(user, "curator");
    // The Enter that checked the answer does not also leave the result.
    expect(await screen.findByText(game("result.right"))).toBeVisible();
    await waitFor(() => {
      expect(screen.getByRole("button", { name: game("result.next") })).toHaveFocus();
    });
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    create.createAudio = made;
  });

  test("a sound that cannot be played turns the card into a flashcard", async () => {
    const audio = freshAudio();
    const gateway = signedIn();
    gateway.vocabulary.queue = [byEar(1)];
    open("/vocabulary/review", gateway);
    await heading(game("ear.title"));
    act(() => {
      audio.elements.at(-1)?.emit("error");
    });
    await heading(en("session.recall"));
    expect(gateway.vocabulary.sentOps).toHaveLength(0);
  });
});

describe("f07_r04_patch_sentence_types_or_chooses", () => {
  test("every whole word is blanked, and a fast typed answer is easy", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [patch(1, "art", "Art lovers start early; modern art sells.")];
    open("/vocabulary/review", gateway);
    await heading(game("patch.title"));
    expect(screen.getByText("____ lovers start early; modern ____ sells.")).toBeVisible();
    expect(screen.getByText("meaning 1")).toBeVisible();
    await typeAnswer(user, "Art");
    expect(await screen.findByText(game("result.right"))).toBeVisible();
    expect(rating("easy")).toBeChecked();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({
      game: "patch_sentence",
      rating: "easy",
    });
  });

  test("by choice it is never easy, has no rating control, and is hard when slow", async () => {
    const user = fakeClock();
    const gateway = signedIn();
    gateway.vocabulary.queue = [
      patch(1, "curator", "The curator left."),
      patch(2, "curator", "Ask a curator."),
    ];
    open("/vocabulary/review", gateway);
    await heading(game("patch.title"));
    await user.click(screen.getByRole("button", { name: game("patch.choices") }));
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(screen.getByRole("group", { name: game("catch.choices") })).toContainElement(
      document.activeElement as HTMLElement,
    );
    await user.click(screen.getByRole("button", { name: /curator$/ }));
    expect(await screen.findByText(game("result.right"))).toBeVisible();
    expect(screen.queryByRole("group", { name: game("result.rating") })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: game("result.next") }));
    await user.click(await screen.findByRole("button", { name: game("patch.choices") }));
    await advance(16_000);
    await user.click(screen.getByRole("button", { name: /curator$/ }));
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(2);
    });
    expect(gateway.vocabulary.sentOps).toMatchObject([{ rating: "good" }, { rating: "hard" }]);
  });

  test("a sentence without the whole word is a flashcard", async () => {
    const gateway = signedIn();
    gateway.vocabulary.queue = [patch(1, "art", "We start now.")];
    open("/vocabulary/review", gateway);
    await heading("art");
    expect(screen.queryByRole("heading", { name: game("patch.title") })).not.toBeInTheDocument();
  });
});

describe("f07_r04_phrase_match_hides_the_word", () => {
  test("keys answer; the word shows only afterwards; wrong is forgot", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [phrase(1), phrase(2)];
    open("/vocabulary/review", gateway);
    await heading(game("phrase.title"));
    expect(screen.getByText("meaning 1")).toBeVisible();
    expect(screen.queryByText("progress")).not.toBeInTheDocument();
    await user.keyboard("1");
    expect(await screen.findByText(game("result.right"))).toBeVisible();
    expect(screen.getByText("progress")).toBeVisible();
    expect(screen.queryByRole("group", { name: game("result.rating") })).not.toBeInTheDocument();
    await user.keyboard("{Enter}");
    await screen.findByText("meaning 2");
    await user.keyboard("2");
    expect(await screen.findByText(game("result.wrong"))).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(2);
    });
    expect(gateway.vocabulary.sentOps).toMatchObject([
      { rating: "good", game: "collocation_match" },
      { rating: "again" },
    ]);
  });

  test("more than ten seconds is hard, and without a meaning the word is shown", async () => {
    const user = fakeClock();
    const gateway = signedIn();
    gateway.vocabulary.queue = [phrase(1, { meaning: { vi: null, en: null } })];
    open("/vocabulary/review", gateway);
    await heading(game("phrase.title"));
    expect(screen.getByText("progress")).toBeVisible();
    await advance(11_000);
    await user.keyboard("1");
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({ rating: "hard" });
  });
});

test.each([
  ["type by ear", byEar(1), "ear.title"],
  ["patch sentence", patch(1, "curator", "The curator left."), "patch.title"],
  ["phrase match", phrase(1), "phrase.title"],
])("a11y: %s", async (_name, item, title) => {
  const gateway = signedIn();
  gateway.vocabulary.queue = [item];
  const { container } = open("/vocabulary/review", gateway);
  await heading(game(title));
  expect(await violationsIn(container)).toEqual([]);
});
