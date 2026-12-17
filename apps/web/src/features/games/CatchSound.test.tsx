import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../test/a11y";
import { audioEnv } from "../import/review/audio-env";
import { choicesFor, makeGameItem, makeSoundItem } from "../../test/fake-vocabulary";
import { en, freshAudio, game, heading, open, setHidden, signedIn } from "../../test/vocab-harness";

const ROUND = "POST /api/v1/games/catch_sound/rounds";

const createAudio = audioEnv.createAudio;

afterEach(() => {
  vi.useRealTimers();
  setHidden(false);
  audioEnv.createAudio = createAudio;
});

const choice = (word: string) => screen.getByRole("button", { name: new RegExp(`${word}$`) });

async function ready(word = "word1") {
  await waitFor(() => {
    expect(choice(word)).toBeEnabled();
  });
}

function fakeClock() {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  return userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTime(ms) });
}

const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

describe("catch the sound", () => {
  test.each([
    ["right and quick", 3000, "word1", true, "good"],
    ["right and slow", 6000, "word1", true, "hard"],
    ["wrong", 1000, "other", true, "again"],
    ["no timer, slow", 60_000, "word1", false, "good"],
    ["no timer, wrong", 1000, "other", false, "again"],
  ])("f07_r10_catch_sound_rates_by_answer_and_time: %s", async (_n, wait, word, timer, rating) => {
    const user = fakeClock();
    localStorage.setItem("learn-ielts:vocab-prefs:v1", JSON.stringify({ games: true, timer }));
    const gateway = signedIn();
    gateway.vocabulary.queue = [makeSoundItem(1)];
    open("/vocabulary/review", gateway);
    await heading(game("catch.title"));
    await ready();
    expect(screen.queryByRole("heading", { name: "word1" })).not.toBeInTheDocument();
    await advance(wait);
    await user.click(choice(word));
    expect(
      await screen.findByText(game(word === "word1" ? "result.right" : "result.wrong")),
    ).toBeVisible();
    expect(screen.getByText(game("result.correct", { word: "word1" }))).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({ game: "catch_sound", rating });
    expect(screen.queryByRole("button", { name: en("session.undo") })).not.toBeInTheDocument();
  });

  test("f07_r10_catch_sound_timeout_is_forgot", async () => {
    fakeClock();
    const gateway = signedIn();
    gateway.vocabulary.queue = [makeSoundItem(1)];
    open("/vocabulary/review", gateway);
    await ready();
    expect(screen.getByText(game("catch.time", { seconds: 8 }))).toBeInTheDocument();
    await advance(8100);
    expect(await screen.findByText(game("result.timeout"))).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({ rating: "again" });
  });

  test("f07_r10_catch_sound_is_untimed_after_the_page_was_hidden", async () => {
    const user = fakeClock();
    const gateway = signedIn();
    gateway.vocabulary.queue = [makeSoundItem(1)];
    open("/vocabulary/review", gateway);
    await ready();
    act(() => {
      setHidden(true);
    });
    await advance(20_000);
    act(() => {
      setHidden(false);
    });
    await user.click(choice("word1"));
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({ rating: "good" });
  });

  test("number keys answer once, and Enter goes on", async () => {
    const user = userEvent.setup();
    const audio = freshAudio();
    const gateway = signedIn();
    gateway.vocabulary.queue = [makeSoundItem(1), makeSoundItem(2)];
    open("/vocabulary/review", gateway);
    await ready();
    await user.click(screen.getByRole("button", { name: game("catch.replay") }));
    expect(audio.elements.length).toBeGreaterThan(0);
    await user.keyboard("1");
    expect(await screen.findByText(game("result.right"))).toBeVisible();
    await user.keyboard("2");
    await user.keyboard("{Enter}");
    await ready("word2");
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps).toMatchObject([{ rating: "good" }]);
  });

  test("a game without sound or four choices is a flashcard", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [
      makeSoundItem(1, { choices: choicesFor("word1").slice(0, 3) }),
      makeSoundItem(2),
    ];
    const audio = freshAudio();
    open("/vocabulary/review", gateway);
    await heading(en("session.recall"));
    await user.keyboard(" ");
    await user.keyboard("3");
    await ready("word2");
    act(() => {
      audio.elements.at(-1)?.emit("error");
    });
    // Sound that cannot be played turns the game into a card, without a rating.
    await heading(en("session.recall"));
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({ game: "flashcard" });
  });
});

describe("round", () => {
  test("f07_r04_a_round_sends_its_results", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.round = Array.from({ length: 8 }, (_, i) => makeGameItem(i + 1));
    open("/vocabulary/play/catch_sound", gateway);
    for (let n = 1; n <= 8; n += 1) {
      await screen.findByText(en("round.progress", { current: n, total: 8 }));
      await ready(`word${String(n)}`);
      await user.click(choice(n === 8 ? "other" : `word${String(n)}`));
      await user.click(await screen.findByRole("button", { name: game("result.next") }));
    }
    expect(await screen.findByText(en("round.score", { right: 7, total: 8 }))).toBeVisible();
    await waitFor(() => {
      expect(screen.getByRole("heading", { name: en("round.end") })).toHaveFocus();
    });
    expect(screen.queryByText(en("round.skipped", { count: 1 }))).not.toBeInTheDocument();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(8);
    });
    expect(gateway.calls.find((call) => call.path.endsWith("/rounds"))?.body).toEqual({ size: 8 });
    await user.click(screen.getByRole("button", { name: en("round.again") }));
    await screen.findByText(en("round.progress", { current: 1, total: 8 }));
    const keys = gateway.calls.filter((c) => c.path.endsWith("/rounds")).map((c) => c.key);
    expect(new Set(keys).size).toBe(2);
  });

  test("too few cards, an unplayable item and an exam", async () => {
    const few = open("/vocabulary/play/catch_sound");
    expect(await screen.findByText(en("round.tooFew.catch_sound"))).toBeVisible();
    few.unmount();

    const gateway = signedIn();
    gateway.vocabulary.round = [makeGameItem(1, { audio_uk_url: null })];
    const skipped = open("/vocabulary/play/catch_sound", gateway);
    expect(await screen.findByText(en("round.noSound"))).toBeVisible();
    expect(gateway.vocabulary.sentOps).toHaveLength(0);
    skipped.unmount();

    gateway.script(ROUND, { status: 409, code: "EXAM_IN_PROGRESS" });
    open("/vocabulary/play/catch_sound", gateway);
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
  });

  test("f07_r04_a_round_without_any_sound_says_so_and_can_be_started_again", async () => {
    const user = userEvent.setup();
    const audio = freshAudio();
    const gateway = signedIn();
    gateway.vocabulary.round = [makeGameItem(1), makeGameItem(2)];
    open("/vocabulary/play/catch_sound", gateway);
    await ready("word1");
    act(() => {
      audio.elements.at(-1)?.emit("error");
    });
    await ready("word2");
    act(() => {
      audio.elements.at(-1)?.emit("error");
    });
    expect(await screen.findByText(en("round.noSound"))).toBeVisible();
    expect(screen.queryByText(en("round.score", { right: 0, total: 0 }))).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: en("round.end") })).toHaveFocus();
    expect(screen.getByRole("link", { name: en("backToToday") })).toBeVisible();
    expect(gateway.vocabulary.sentOps).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: en("round.newRound") }));
    await ready("word1");
  });

  test("f07_r04_a_round_says_how_many_sounds_were_skipped", async () => {
    const user = userEvent.setup();
    const audio = freshAudio();
    const gateway = signedIn();
    gateway.vocabulary.round = [makeGameItem(1), makeGameItem(2)];
    open("/vocabulary/play/catch_sound", gateway);
    await ready("word1");
    act(() => {
      audio.elements.at(-1)?.emit("error");
    });
    await ready("word2");
    await user.click(choice("word2"));
    await user.click(await screen.findByRole("button", { name: game("result.next") }));
    expect(await screen.findByText(en("round.score", { right: 1, total: 1 }))).toBeVisible();
    expect(screen.getByText(en("round.skipped", { count: 1 }))).toBeVisible();
  });

  test("f07_r01_exam_opened_during_a_round_removes_the_words", async () => {
    const gateway = signedIn();
    gateway.vocabulary.round = [makeGameItem(1)];
    open("/vocabulary/play/catch_sound", gateway);
    await ready();
    gateway.script("GET /api/v1/reviews/queue", { status: 409, code: "EXAM_IN_PROGRESS" });
    act(() => {
      setHidden(true);
      setHidden(false);
    });
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByRole("button", { name: /word1$/ })).not.toBeInTheDocument();
  });

  test("f07_r10_blocked_autoplay_asks_to_press_play", async () => {
    const user = userEvent.setup();
    freshAudio();
    const create = audioEnv.createAudio;
    let blocked = true;
    audioEnv.createAudio = () => {
      const element = create();
      const play = element.play;
      element.play = () =>
        blocked ? Promise.reject(new DOMException("blocked", "NotAllowedError")) : play();
      return element;
    };
    const gateway = signedIn();
    gateway.vocabulary.round = [makeGameItem(1)];
    open("/vocabulary/play/catch_sound", gateway);
    expect(await screen.findByText(game("catch.pressPlay"))).toBeVisible();
    expect(screen.queryByText(game("catch.time", { seconds: 8 }))).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: game("catch.replay") })).not.toBeInTheDocument();
    expect(choice("word1")).toBeDisabled();

    blocked = false;
    await user.click(screen.getByRole("button", { name: game("catch.play") }));
    await ready();
    expect(screen.queryByText(game("catch.pressPlay"))).not.toBeInTheDocument();
    expect(screen.getByText(game("catch.time", { seconds: 8 }))).toBeInTheDocument();
    expect(screen.getByRole("button", { name: game("catch.replay") })).toBeVisible();
  });

  test("a sound that is still loading is not reported as blocked", async () => {
    freshAudio();
    const create = audioEnv.createAudio;
    audioEnv.createAudio = () => {
      const element = create();
      element.play = () => new Promise<void>(() => undefined);
      return element;
    };
    const gateway = signedIn();
    gateway.vocabulary.round = [makeGameItem(1)];
    open("/vocabulary/play/catch_sound", gateway);
    expect(await screen.findByRole("button", { name: game("catch.play") })).toBeVisible();
    expect(screen.queryByText(game("catch.pressPlay"))).not.toBeInTheDocument();
    expect(screen.queryByText(game("catch.time", { seconds: 8 }))).not.toBeInTheDocument();
  });

  test("an unknown game is not found", async () => {
    open("/vocabulary/play/flashcard");
    expect(await screen.findByRole("heading", { name: "Page not found" })).toBeVisible();
  });

  test("the game is accessible", async () => {
    const gateway = signedIn();
    gateway.vocabulary.round = [makeGameItem(1)];
    const view = open("/vocabulary/play/catch_sound", gateway);
    await ready();
    expect(await violationsIn(view.container)).toEqual([]);
  });
});
