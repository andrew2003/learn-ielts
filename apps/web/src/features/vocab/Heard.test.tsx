import { onlineManager } from "@tanstack/react-query";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../test/a11y";
import { ensureFakeAudio } from "../../test/fake-audio";
import type { FakeAudio } from "../../test/fake-audio";
import { cardId, makeCard, makeClip } from "../../test/fake-vocabulary";
import type { FakeClip } from "../../test/fake-vocabulary";
import { viText } from "../../test/vi";
import { en, freshAudio, open, signedIn } from "../../test/vocab-harness";
import { setViewport } from "../../test/viewport";
import { resetYouGlish, youglishEnv } from "./clips/youglish-env";
import type { YouGlishWidgetOptions } from "./clips/youglish-env";

const path = `/vocabulary/words/${cardId(1)}`;
const CLIPS = `GET /api/v1/cards/${cardId(1)}/clips`;
const CONTEXTS = `POST /api/v1/cards/${cardId(1)}/contexts`;
const HOSTS = /youglish|youtube/i;

const saved = { ...youglishEnv };
const injected: HTMLScriptElement[] = [];
const widgets: FakeWidget[] = [];

class FakeWidget {
  readonly fetched: unknown[][] = [];
  readonly listeners: string[] = [];
  closed = false;
  constructor(
    readonly target: string,
    readonly options: YouGlishWidgetOptions,
  ) {
    widgets.push(this);
  }
  fetch(...args: unknown[]) {
    this.fetched.push(args);
  }
  close() {
    this.closed = true;
  }
  addEventListener(name: string) {
    this.listeners.push(name);
  }
}

/** The script "arrives": nothing is put in the document, so nothing reaches the network. */
function answerScript(script: HTMLScriptElement): void {
  injected.push(script);
  queueMicrotask(() => {
    window.YG = { Widget: FakeWidget };
    window.onYouglishAPIReady?.();
  });
}

beforeEach(() => {
  setViewport(1280);
  freshAudio();
  injected.length = 0;
  widgets.length = 0;
  youglishEnv.standalone = () => false;
  youglishEnv.shortSide = () => 800;
  youglishEnv.inject = answerScript;
});

afterEach(() => {
  Object.assign(youglishEnv, saved);
  resetYouGlish();
  delete window.YG;
  delete window.onYouglishAPIReady;
  vi.restoreAllMocks();
  onlineManager.setOnline(true);
});

function withClips(clips: FakeClip[] = [makeClip(1), makeClip(2), makeClip(3)]) {
  const gateway = signedIn();
  gateway.vocabulary.cards = [makeCard(1)];
  gateway.vocabulary.clips = clips;
  return gateway;
}

async function openClips(gateway = withClips()) {
  const user = userEvent.setup();
  const view = open(path, gateway);
  await user.click(await screen.findByRole("button", { name: en("heard.load") }));
  return { user, gateway, view };
}

const region = () => screen.getByRole("region", { name: en("heard.title") });
const press = (user: ReturnType<typeof userEvent.setup>, key: string) =>
  user.click(within(region()).getByRole("button", { name: en(key) }));
const sentence = () => region().querySelector("blockquote")?.textContent;
const lastAudio = (): FakeAudio => {
  const element = ensureFakeAudio().elements.at(-1);
  if (element === undefined) {
    throw new Error("no audio element");
  }
  return element;
};

describe("clips of the learner's own audio", () => {
  test("f07_r15_another_clip_slow_and_repeat", async () => {
    const { user, gateway, view } = await openClips();
    await within(region()).findByText("Test 1", { exact: false });
    expect(region().querySelector("mark")).toHaveTextContent("word1");
    await press(user, "heard.play");
    const first = lastAudio();
    expect(first.src).toBe("https://media.example.test/part1.mp3");
    expect(first.currentTime).toBe(10);
    expect(first.paused).toBe(false);
    act(() => {
      first.at(13);
    });
    expect(first.paused).toBe(true);

    await press(user, "heard.slow");
    await press(user, "heard.repeat");
    await press(user, "heard.play");
    expect(first.playbackRate).toBe(0.75);
    expect(first.preservesPitch).toBe(true);
    act(() => {
      first.at(13);
    });
    expect(first.paused).toBe(false);
    expect(first.currentTime).toBe(10);
    await press(user, "heard.repeat");
    act(() => {
      first.at(13);
    });
    expect(first.paused).toBe(true);

    await press(user, "heard.play");
    await press(user, "heard.another");
    expect(first.paused).toBe(true);
    expect(sentence()).toContain("Sentence 2");
    await press(user, "heard.play");
    expect(lastAudio()).not.toBe(first);
    expect(lastAudio().playbackRate).toBe(0.75);
    await press(user, "heard.another");
    expect(gateway.count(CLIPS)).toBe(1);
    gateway.vocabulary.clips = [makeClip(4)];
    await press(user, "heard.another");
    await waitFor(() => {
      expect(sentence()).toContain("Sentence 4");
    });
    expect(gateway.count(CLIPS)).toBe(2);

    await press(user, "heard.play");
    const playing = lastAudio();
    view.unmount();
    expect(playing.paused).toBe(true);
  });

  test("f07_r15_accent_filters_the_clips", async () => {
    const { user } = await openClips(
      withClips([makeClip(1), makeClip(2, { accent: "american" }), makeClip(3, { accent: null })]),
    );
    const group = await within(region()).findByRole("group", { name: en("heard.accents") });
    expect(within(group).getAllByRole("radio")).toHaveLength(3);
    expect(within(group).queryByRole("radio", { name: en("heard.accent.australian") })).toBeNull();
    await user.click(within(group).getByRole("radio", { name: en("heard.accent.american") }));
    expect(sentence()).toContain("Sentence 2");
    await press(user, "heard.another");
    await waitFor(() => {
      expect(sentence()).toContain("Sentence 2");
    });
  });

  test("f07_r05_a_heard_sentence_is_saved_to_the_card", async () => {
    const gateway = withClips([makeClip(1), makeClip(2, { text: `word1 ${"a".repeat(500)}` })]);
    gateway.script(CONTEXTS, "network");
    const { user } = await openClips(gateway);
    await within(region()).findByText("Test 1", { exact: false });
    await press(user, "heard.save");
    expect(await within(region()).findByText(en("heard.saveFailed"))).toBeVisible();
    await press(user, "heard.save");
    expect(await within(region()).findByText(en("heard.saved"))).toBeVisible();
    const calls = gateway.calls.filter((call) => call.path.endsWith("/contexts"));
    expect(calls.map((call) => call.headers.get("Idempotency-Key"))).toEqual([
      calls[0]?.headers.get("Idempotency-Key"),
      calls[0]?.headers.get("Idempotency-Key"),
    ]);
    expect(gateway.vocabulary.savedContexts).toEqual([
      {
        cardId: cardId(1),
        body: {
          sentence: "Sentence 1 says word1 clearly.",
          source_kind: "listening",
          section_id: makeClip(1).section_id,
          start_ms: 10_000,
          end_ms: 13_000,
        },
      },
    ]);
    expect(screen.getByText(en("card.from.listening"))).toBeVisible();

    await press(user, "heard.another");
    expect(within(region()).getByRole("button", { name: en("heard.save") })).toBeDisabled();
    expect(within(region()).getByText(en("heard.tooLong"))).toBeVisible();
    await press(user, "heard.another");
    await waitFor(() => {
      expect(gateway.count(CLIPS)).toBe(2);
    });
    gateway.script(CONTEXTS, {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "contexts", code: "TOO_MANY" }],
    });
    await waitFor(() => {
      expect(sentence()).toContain("Sentence 1");
    });
    await press(user, "heard.save");
    expect(await within(region()).findByText(en("heard.full"))).toBeVisible();
  });

  test("f07_r05_a_save_result_stays_with_its_own_clip", async () => {
    const gateway = withClips([makeClip(1), makeClip(2, { accent: "american" })]);
    const { user } = await openClips(gateway);
    await within(region()).findByText("Test 1", { exact: false });
    const absent = (key: string) => {
      expect(within(region()).queryByText(en(key))).toBeNull();
    };

    await press(user, "heard.save");
    expect(await within(region()).findByText(en("heard.saved"))).toBeVisible();
    await press(user, "heard.another");
    expect(sentence()).toContain("Sentence 2");
    absent("heard.saved");
    await press(user, "heard.another");
    await waitFor(() => {
      expect(sentence()).toContain("Sentence 1");
    });
    await user.click(screen.getByRole("radio", { name: en("heard.accent.american") }));
    expect(sentence()).toContain("Sentence 2");
    absent("heard.saved");

    gateway.script(CONTEXTS, "network");
    await press(user, "heard.save");
    expect(await within(region()).findByText(en("heard.saveFailed"))).toBeVisible();
    await user.click(screen.getByRole("radio", { name: en("heard.accent.all") }));
    expect(sentence()).toContain("Sentence 1");
    absent("heard.saveFailed");

    await press(user, "heard.another");
    expect(sentence()).toContain("Sentence 2");
    gateway.delayNext(CONTEXTS, 50);
    await press(user, "heard.save");
    await press(user, "heard.another");
    await waitFor(() => {
      expect(sentence()).toContain("Sentence 1");
    });
    await waitFor(() => {
      expect(screen.getAllByText(en("card.from.listening"))).toHaveLength(2);
    });
    absent("heard.saved");
  });

  test("f07_r05_clips_empty_locked_offline_and_missing", async () => {
    const empty = await openClips(withClips([]));
    expect(await screen.findByText(en("heard.none"))).toBeVisible();
    empty.view.unmount();

    const failing = withClips();
    failing.script(CLIPS, { status: 503, code: "UNAVAILABLE" });
    const broken = await openClips(failing);
    await broken.user.click(await within(region()).findByRole("button", { name: /try again/i }));
    expect(await within(region()).findByText("Test 1", { exact: false })).toBeVisible();
    broken.view.unmount();

    const gone = withClips();
    gone.script(CLIPS, { status: 404, code: "NOT_FOUND" });
    const missing = await openClips(gone);
    expect(await within(region()).findByText(en("card.notFound"))).toBeVisible();
    missing.view.unmount();

    const user = userEvent.setup();
    const offline = withClips();
    const view = open(path, offline);
    await screen.findByRole("button", { name: en("heard.load") });
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    act(() => {
      window.dispatchEvent(new Event("offline"));
    });
    await press(user, "heard.load");
    expect(within(region()).getByText(en("heard.offline"))).toBeVisible();
    expect(offline.count(CLIPS)).toBe(0);
    act(() => {
      vi.restoreAllMocks();
      window.dispatchEvent(new Event("online"));
    });
    view.unmount();

    const exam = await openClips(withClips([makeClip(1)]));
    await within(region()).findByText("Test 1", { exact: false });
    exam.gateway.script(CLIPS, { status: 409, code: "EXAM_IN_PROGRESS" });
    await press(exam.user, "heard.another");
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(screen.queryByText(/Sentence 1/)).toBeNull();
    expect(screen.queryByText("word1")).toBeNull();
    expect(screen.queryByRole("button", { name: en("youglish.show") })).toBeNull();
  });

  test("audio that fails or has expired asks for the list once more, then offers a retry", async () => {
    const { user, gateway } = await openClips(withClips([makeClip(1)]));
    await within(region()).findByText("Test 1", { exact: false });
    await press(user, "heard.play");
    act(() => {
      lastAudio().emit("error");
    });
    await waitFor(() => {
      expect(gateway.count(CLIPS)).toBe(2);
    });
    await waitFor(() => {
      expect(ensureFakeAudio().elements).toHaveLength(2);
    });
    act(() => {
      lastAudio().emit("error");
    });
    expect(await within(region()).findByText(en("heard.audioFailed"))).toBeVisible();
    expect(gateway.count(CLIPS)).toBe(2);
    gateway.vocabulary.clips = [makeClip(1, { expires_at: "2020-01-01T00:00:00Z" })];
    await user.click(within(region()).getByRole("button", { name: /try again/i }));
    await within(region()).findByText("Test 1", { exact: false });
    await press(user, "heard.play");
    expect(await within(region()).findByText(en("heard.audioFailed"))).toBeVisible();
    expect(gateway.count(CLIPS)).toBe(4);
  });

  test("each clip the learner moves to gets its own silent re-read", async () => {
    const { user, gateway } = await openClips(withClips([makeClip(1), makeClip(2)]));
    await within(region()).findByText("Test 1", { exact: false });
    await press(user, "heard.play");
    act(() => {
      lastAudio().emit("error");
    });
    await waitFor(() => {
      expect(ensureFakeAudio().elements).toHaveLength(2);
    });
    await press(user, "heard.another");
    await press(user, "heard.play");
    act(() => {
      lastAudio().emit("error");
    });
    await waitFor(() => {
      expect(gateway.count(CLIPS)).toBe(3);
    });
    expect(within(region()).queryByText(en("heard.audioFailed"))).toBeNull();
  });

  test("a failed audio whose new links cannot be read offers the retry", async () => {
    const { user, gateway } = await openClips(withClips([makeClip(1)]));
    await within(region()).findByText("Test 1", { exact: false });
    await press(user, "heard.play");
    gateway.script(CLIPS, { status: 503, code: "UNAVAILABLE" });
    act(() => {
      lastAudio().emit("error");
    });
    expect(await within(region()).findByText(en("heard.audioFailed"))).toBeVisible();
  });
});

const thirdParty = () =>
  [...document.querySelectorAll("script, iframe, link, img")].filter((element) =>
    HOSTS.test(element.getAttribute("src") ?? element.getAttribute("href") ?? ""),
  );
const showButton = () => screen.queryByRole("button", { name: en("youglish.show") });

describe("YouGlish", () => {
  test("f07_r05_nothing_third_party_loads_before_the_press", async () => {
    const { user, gateway, view } = await openClips();
    const button = await screen.findByRole("button", { name: en("youglish.show") });
    expect(injected).toHaveLength(0);
    expect(thirdParty()).toEqual([]);
    expect(gateway.calls.filter((call) => HOSTS.test(call.path))).toEqual([]);
    expect(screen.getByText(en("youglish.notice"))).toBeVisible();
    expect(screen.getByRole("link", { name: en("youglish.youtube") })).toHaveAttribute(
      "href",
      "https://www.youtube.com/t/terms",
    );
    expect(screen.getByRole("link", { name: en("youglish.privacy") })).toHaveAttribute(
      "href",
      "https://policies.google.com/privacy",
    );
    expect(screen.queryByText(en("youglish.powered"))).toBeNull();
    await user.click(button);
    expect(await screen.findByText(en("youglish.powered"))).toBeVisible();
    await waitFor(() => {
      expect(widgets[0]?.fetched).toEqual([["word1", "english"]]);
    });
    expect(injected.map((script) => script.src)).toEqual([
      "https://youglish.com/public/emb/widget.js",
    ]);
    expect(widgets[0]?.options.components).toBe(8 + 16 + 64);
    view.unmount();
    expect(widgets[0]?.closed).toBe(true);

    const again = await openClips();
    await again.user.click(await screen.findByRole("button", { name: en("youglish.show") }));
    await waitFor(() => {
      expect(widgets).toHaveLength(2);
    });
    expect(injected).toHaveLength(1);
  });

  test("f07_r15_the_accent_choice_is_passed_to_youglish", async () => {
    const { user } = await openClips(
      withClips([makeClip(1), makeClip(2, { accent: "australian" })]),
    );
    await user.click(await screen.findByRole("button", { name: en("youglish.show") }));
    await waitFor(() => {
      expect(widgets[0]?.fetched).toHaveLength(1);
    });
    await user.click(screen.getByRole("radio", { name: en("heard.accent.australian") }));
    await waitFor(() => {
      expect(widgets.at(-1)?.fetched.at(-1)).toEqual(["word1", "english", "aus"]);
    });
  });

  test("f07_r05_youglish_is_hidden_when_not_allowed", async () => {
    const hidden: [string, (gateway: ReturnType<typeof withClips>) => void][] = [
      [
        "flag",
        (gateway) => {
          gateway.vocabulary.youglishAllowed = false;
        },
      ],
      [
        "phone width",
        () => {
          setViewport(360);
        },
      ],
      [
        "short side",
        () => {
          youglishEnv.shortSide = () => 500;
        },
      ],
      [
        "standalone",
        () => {
          youglishEnv.standalone = () => true;
        },
      ],
    ];
    for (const [name, prepare] of hidden) {
      setViewport(1280);
      youglishEnv.standalone = () => false;
      youglishEnv.shortSide = () => 800;
      const gateway = withClips();
      prepare(gateway);
      const rig = await openClips(gateway);
      await within(region()).findByText("Test 1", { exact: false });
      expect(showButton(), name).toBeNull();
      rig.view.unmount();
    }

    setViewport(1280);
    youglishEnv.standalone = () => false;
    const rig = await openClips();
    await screen.findByRole("button", { name: en("youglish.show") });
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    act(() => {
      window.dispatchEvent(new Event("offline"));
    });
    expect(showButton(), "offline").toBeNull();
    act(() => {
      vi.restoreAllMocks();
      window.dispatchEvent(new Event("online"));
    });
    rig.view.unmount();
  });

  test.each([
    [
      "script error",
      (script: HTMLScriptElement) => {
        queueMicrotask(() => {
          script.onerror?.(new Event("error"));
        });
      },
    ],
    ["timeout", () => undefined],
  ])("f07_r05_youglish_is_hidden_when_not_allowed: %s", async (_name, inject) => {
    youglishEnv.inject = inject;
    youglishEnv.timeoutMs = 30;
    const { user } = await openClips();
    await user.click(await screen.findByRole("button", { name: en("youglish.show") }));
    await waitFor(() => {
      expect(screen.queryByRole("heading", { name: en("youglish.title") })).toBeNull();
    });
    expect(within(region()).getByRole("button", { name: en("heard.play") })).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("f07_r15_youglish_saves_only_typed_text", async () => {
    const { user, gateway } = await openClips(withClips([]));
    await user.click(await screen.findByRole("button", { name: en("youglish.show") }));
    await user.type(
      await screen.findByRole("textbox", { name: en("youglish.typed") }),
      "A word1 I heard",
    );
    await user.click(screen.getByRole("button", { name: en("youglish.save") }));
    expect(await screen.findByText(en("heard.saved"))).toBeVisible();
    expect(gateway.vocabulary.savedContexts.map((call) => call.body)).toEqual([
      { sentence: "A word1 I heard", source_kind: "manual" },
    ]);
    expect(widgets[0]?.listeners).toEqual([]);
    expect(widgets[0]?.options).not.toHaveProperty("events");
  });

  test("f07_r15_new_screens_are_accessible_in_both_languages", async () => {
    const { user, view } = await openClips();
    await user.click(await screen.findByRole("button", { name: en("youglish.show") }));
    await screen.findByText(en("youglish.powered"));
    expect(await violationsIn(view.container)).toEqual([]);
    for (const key of ["heard.title", "heard.play", "youglish.notice", "youglish.typed"]) {
      expect(viText(key, "vocab")).not.toBe(en(key));
    }
  });
});
