import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import "../../../test/idb";
import { violationsIn } from "../../../test/a11y";
import { drillGateway, NUMBER_SENTENCES, sectionUuid } from "../../../test/drill-fixtures";
import { installFakeAudio } from "../../../test/fake-audio";
import { renderApp } from "../../../test/render-app";
import { setViewport } from "../../../test/viewport";
import { i18n } from "../../../i18n/setup";
import { SegmentPlayer } from "../player/segment-player";

const en = i18n.getFixedT("en", "listening");
const enApp = i18n.getFixedT("en", "app");
const enLib = i18n.getFixedT("en", "library");

const open = (
  kind: string,
  gateway = drillGateway([{ texts: NUMBER_SENTENCES }]),
  theme?: "dark",
) =>
  renderApp({
    gateway,
    path: `/listening/drills/${kind}`,
    language: "en",
    ...(theme === undefined ? {} : { theme }),
  });

const answerBox = () => screen.findByRole("textbox", { name: en("drill.answer.numbers") });
const hasText = (text: string) => document.body.textContent.includes(text);
const shownSentences = () => NUMBER_SENTENCES.filter(hasText);
const numberIn = (text: string) => /\d+/.exec(text)?.[0] ?? "";
/** The numbers of the sections whose transcript was asked, in order. */
const askedSections = (gateway: ReturnType<typeof drillGateway>) =>
  gateway.calls
    .filter((call) => call.path.endsWith("/transcript"))
    .map((call) => Number(call.path.split("/").at(-2)?.split("-").at(-1)?.replace(/^0+b/, "")));

async function reveal(user: ReturnType<typeof userEvent.setup>) {
  await user.type(await answerBox(), "999999{Enter}");
  const [sentence] = shownSentences();
  return sentence ?? "";
}

afterEach(() => {
  // The query library stays offline until it hears otherwise, and only listens while mounted.
  window.dispatchEvent(new Event("online"));
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("drill page", () => {
  test("f03_r14_the_sentence_is_hidden_until_the_answer", async () => {
    const user = userEvent.setup();
    open("numbers");
    expect(await answerBox()).toHaveAccessibleName(/first number/i);
    expect(shownSentences()).toEqual([]);
    await user.click(screen.getByRole("button", { name: en("drill.play") }));
    expect(shownSentences()).toEqual([]);
    await user.type(await answerBox(), "1");
    await user.click(screen.getByRole("button", { name: en("drill.check") }));
    expect(shownSentences()).toHaveLength(1);
  });

  test("f03_r14_drill_flow_by_keyboard", async () => {
    const user = userEvent.setup();
    const audio = installFakeAudio();
    open("numbers");
    await answerBox();
    const stored = [vi.spyOn(Storage.prototype, "setItem"), vi.spyOn(indexedDB, "open")];
    const play = vi.spyOn(SegmentPlayer.prototype, "playSegment");

    (await answerBox()).focus();
    const wrong = await reveal(user);
    expect(screen.getByText(en("drill.wrong", { expected: numberIn(wrong) }))).toBeInTheDocument();
    const feedback = screen.getByRole("group", { name: en("drill.result") });
    expect(feedback).toHaveFocus();
    await user.keyboard("r");
    expect(play).toHaveBeenCalledTimes(1);
    await user.keyboard("{Enter}");
    expect(await answerBox()).toHaveFocus();
    expect(await answerBox()).toHaveValue("");

    for (let at = 1; at < 4; at += 1) {
      const before = play.mock.calls.length;
      await user.keyboard("r");
      expect(play).toHaveBeenCalledTimes(before);
      await user.clear(await answerBox());
      await user.tab({ shift: true });
      await user.keyboard("r");
      expect(play).toHaveBeenCalledTimes(before + 1);
      const startMs = play.mock.calls.at(-1)?.[0].startMs ?? 0;
      (await answerBox()).focus();
      await user.keyboard(`${numberIn(NUMBER_SENTENCES[startMs / 5000] ?? "")}{Enter}`);
      expect(screen.getByText(en("drill.right"))).toBeInTheDocument();
      await user.keyboard("{Enter}");
    }
    expect(await screen.findByText(en("drill.score", { score: 3, total: 4 }))).toBeInTheDocument();
    expect(screen.getByText(en("drill.hintsUsed", { count: 0 }))).toBeInTheDocument();
    expect(screen.getByRole("link", { name: en("drill.back") })).toHaveAttribute(
      "href",
      "/listening/learn",
    );
    for (const spy of stored) {
      expect(spy).not.toHaveBeenCalled();
    }
    expect(audio.elements.length).toBeGreaterThan(0);
    await user.click(screen.getByRole("button", { name: en("drill.again") }));
    expect(await answerBox()).toBeInTheDocument();
    audio.restore();
  });

  test("f03_r14_names_give_a_hint_that_counts", async () => {
    const user = userEvent.setup();
    open(
      "names",
      drillGateway([
        {
          texts: ["I met Hartley today", "I met Okafor today", "I met Nguyen today"],
        },
      ]),
    );
    for (let at = 0; at < 3; at += 1) {
      await user.click(await screen.findByRole("button", { name: en("drill.hint") }));
      expect(screen.getByText(/starts with/)).toBeInTheDocument();
      await user.type(screen.getByRole("textbox"), "x{Enter}");
      await user.click(screen.getByRole("button", { name: en("drill.next") }));
    }
    expect(screen.getByText(en("drill.hintsUsed", { count: 3 }))).toBeInTheDocument();
  });

  test("f03_r14_traps_and_accents_are_answered_with_choices", async () => {
    const user = userEvent.setup();
    open(
      "traps",
      drillGateway([
        {
          texts: ["Tuesday, sorry, Wednesday", "Friday, no, Monday", "Six, I mean seven"],
        },
      ]),
    );
    const group = await screen.findByRole("group", { name: en("drill.answer.traps") });
    expect(within(group).getAllByRole("radio")).toHaveLength(2);
    expect(screen.getByText(en("drill.pattern"))).toBeInTheDocument();
    await user.click(within(group).getAllByRole("radio")[0] as HTMLElement);
    await user.keyboard("{Enter}");
    expect(screen.getByRole("group", { name: en("drill.result") })).toHaveFocus();
    cleanup();

    const long = ["this sentence has at least six words", "and this one has six words too"];
    open(
      "accents",
      drillGateway([
        { texts: long, accent: { value: "british", source: "user" } },
        { texts: long, accent: { value: "american", source: "ai" } },
      ]),
    );
    const accents = await screen.findByRole("group", { name: en("drill.answer.accents") });
    expect(within(accents).getAllByRole("radio")).toHaveLength(3);
    await user.click(within(accents).getByRole("radio", { name: en("drill.accent.british") }));
    await user.click(screen.getByRole("button", { name: en("drill.check") }));
    const feedback = screen.getByRole("group", { name: en("drill.result") });
    expect(feedback.textContent).toMatch(
      new RegExp(`${en("drill.labelBy.user")}|${en("drill.labelBy.ai")}`),
    );
  });

  test("f03_r14_drill_data_comes_from_transcripts_or_labelled_ai_lessons", async () => {
    open(
      "numbers",
      drillGateway([
        { texts: [], refusal: { status: 404, code: "NO_TRANSCRIPT" } },
        { texts: NUMBER_SENTENCES, source: "ai_made" },
      ]),
    );
    await answerBox();
    expect(screen.getByText("Section 2")).toBeInTheDocument();
    expect(screen.getByText(enLib("source.ai_made"))).toBeInTheDocument();
    cleanup();

    const locked = { status: 409, code: "EXAM_IN_PROGRESS" };
    open(
      "numbers",
      drillGateway([
        { texts: NUMBER_SENTENCES, refusal: locked },
        { texts: NUMBER_SENTENCES, refusal: locked },
      ]),
    );
    expect(await screen.findByText(en("drill.exam"))).toBeInTheDocument();
  });

  test("f03_r14_at_most_three_sections_are_asked_newest_first", async () => {
    const gateway = drillGateway([1, 2, 3, 4].map(() => ({ texts: NUMBER_SENTENCES })));
    open("numbers", gateway);
    await answerBox();
    expect(askedSections(gateway)).toEqual([1, 2, 3]);
  });

  test("f03_r14_sections_that_cannot_be_played_do_not_take_a_place", async () => {
    const own = { texts: NUMBER_SENTENCES };
    const lesson = { texts: NUMBER_SENTENCES, source: "ai_made", audio: false };
    const lessons = drillGateway([lesson, lesson, lesson, own]);
    open("numbers", lessons);
    expect(await answerBox()).toBeInTheDocument();
    expect(askedSections(lessons)).toEqual([1, 2, 3, 4]);
    cleanup();

    const unreadable = { texts: [], refusal: { status: 404, code: "NO_TRANSCRIPT" } };
    const mixed = drillGateway([unreadable, own, lesson, own, own, own]);
    open("numbers", mixed);
    await answerBox();
    expect(askedSections(mixed)).toEqual([1, 2, 3, 4, 5]);
  });

  test("f03_r14_at_most_nine_sections_are_asked", async () => {
    const lesson = { texts: NUMBER_SENTENCES, audio: false };
    const gateway = drillGateway(Array.from({ length: 9 }, () => lesson));
    gateway.content.addTest(
      gateway.me.id,
      { title: "Older", source: "user_upload" },
      {
        sections: [
          {
            id: "0192f2a0-0000-7000-8000-0000000000ff",
            skill: "listening",
            complete: true,
            exam_allowed: true,
            reasons: [],
            parts: [],
          },
        ],
      },
    );
    open("numbers", gateway);
    expect(await screen.findByText(en("drill.empty.numbers"))).toBeInTheDocument();
    expect(askedSections(gateway)).toHaveLength(9);
  });

  test("f03_r14_a_broken_audio_link_is_asked_again_once_and_then_says_so", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTime(ms) });
    const audio = installFakeAudio();
    const gateway = drillGateway([{ texts: NUMBER_SENTENCES }]);
    open("numbers", gateway);
    await answerBox();
    await user.click(screen.getByRole("button", { name: en("drill.play") }));
    gateway.learning.transcriptFailures.set(sectionUuid(1), { status: 500, code: "INTERNAL" });
    const breakAudio = () =>
      act(async () => {
        audio.elements.at(-1)?.emit("error");
        await vi.advanceTimersByTimeAsync(1000);
      });
    await breakAudio();
    await breakAudio();
    expect(askedSections(gateway)).toHaveLength(2);
    expect(screen.getByRole("alert")).toHaveTextContent(en("tool.audioError"));
    audio.restore();
  });

  test("f03_r14_drill_page_states", async () => {
    setViewport(360);
    const slow = drillGateway([{ texts: NUMBER_SENTENCES }]);
    slow.delayMs = 400;
    const loading = open("numbers", slow);
    expect(await screen.findByText(en("drill.loading"))).toBeInTheDocument();
    expect(await violationsIn(loading.container)).toEqual([]);
    cleanup();

    const empty = open("spelling", drillGateway([{ texts: NUMBER_SENTENCES }]), "dark");
    expect(await screen.findByText(en("drill.empty.spelling"))).toBeInTheDocument();
    expect(screen.getByRole("link", { name: en("drill.import") })).toHaveAttribute(
      "href",
      "/import",
    );
    expect(await violationsIn(empty.container)).toEqual([]);
    cleanup();

    open("accents", drillGateway([{ texts: NUMBER_SENTENCES }]));
    expect(await screen.findByText(en("drill.empty.accents"))).toBeInTheDocument();
    cleanup();

    const gateway = drillGateway([
      { texts: NUMBER_SENTENCES, refusal: { status: 429, code: "RATE_LIMITED" } },
    ]);
    const user = userEvent.setup();
    const fixable = open("numbers", gateway);
    const retry = await screen.findByRole("button", { name: enApp("states.retry") });
    expect(await violationsIn(fixable.container)).toEqual([]);
    gateway.learning.transcriptFailures.clear();
    await user.click(retry);
    expect(await answerBox()).toBeInTheDocument();
    expect(await violationsIn(fixable.container)).toEqual([]);
    cleanup();

    const broken = open(
      "numbers",
      drillGateway([{ texts: NUMBER_SENTENCES, refusal: { status: 500, code: "INTERNAL" } }]),
    );
    expect(await screen.findByText(enApp("states.systemTitle"))).toBeInTheDocument();
    expect(screen.getByText("0192f3c0-0000-7000-8000-00000000abcd")).toBeInTheDocument();
    expect(await violationsIn(broken.container)).toEqual([]);
    cleanup();

    open("numbers");
    await answerBox();
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    window.dispatchEvent(new Event("offline"));
    expect(await screen.findByText(en("drill.offline"))).toBeInTheDocument();
    expect(await answerBox()).toBeInTheDocument();
    vi.restoreAllMocks();
    window.dispatchEvent(new Event("online"));
    cleanup();

    open("xyz");
    expect(await screen.findByText(enApp("notFound.message"))).toBeInTheDocument();
  });

  test("f03_r14_the_replay_key_is_off_when_shortcuts_are_off", async () => {
    const user = userEvent.setup();
    localStorage.setItem("learn-ielts.prefs.v1", JSON.stringify({ shortcuts: false }));
    const play = vi.spyOn(SegmentPlayer.prototype, "playSegment");
    open("numbers");
    await answerBox();
    await user.keyboard("r");
    expect(play).not.toHaveBeenCalled();
    expect(screen.queryByText(en("drill.keys"))).toBeNull();
    localStorage.clear();
  });

  test("f03_r14_the_hint_keeps_the_keyboard_in_the_answer", async () => {
    const user = userEvent.setup();
    open(
      "names",
      drillGateway([
        { texts: ["I met Hartley today", "I met Okafor today", "I met Nguyen today"] },
      ]),
    );
    await user.click(await screen.findByRole("button", { name: en("drill.hint") }));
    expect(screen.getByRole("textbox")).toHaveFocus();
  });

  test("f03_r14_speed_can_be_slower_or_faster", async () => {
    const user = userEvent.setup();
    const rate = vi.spyOn(SegmentPlayer.prototype, "setRate");
    open("numbers");
    await answerBox();
    const speeds = screen.getByRole("group", { name: en("drill.speed") });
    expect(within(speeds).getByRole("radio", { name: en("tool.rate", { rate: 1 }) })).toBeChecked();
    await user.click(within(speeds).getByRole("radio", { name: en("tool.rate", { rate: 0.75 }) }));
    await waitFor(() => {
      expect(rate).toHaveBeenLastCalledWith(0.75);
    });
  });
});
