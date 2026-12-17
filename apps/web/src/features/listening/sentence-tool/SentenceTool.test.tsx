import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test } from "vitest";

import "../../../test/idb";
import { violationsIn } from "../../../test/a11y";
import { installFakeAudio } from "../../../test/fake-audio";
import type { FakeAudioControl } from "../../../test/fake-audio";
import { FakeGateway } from "../../../test/fake-gateway";
import { SECTION_ID, sentenceId } from "../../../test/fake-learning";
import { renderApp } from "../../../test/render-app";
import { i18n } from "../../../i18n/setup";
import { TOOL_SETTINGS_KEY } from "./tool-settings";

const en = i18n.getFixedT("en", "listening");
const enApp = i18n.getFixedT("en", "app");
const page = `/listening/sections/${SECTION_ID}`;

const TEXTS = [
  "The library opens at nine on weekdays.",
  "Please bring your passport.",
  "Fees are paid at the desk.",
];

type Sentence = ReturnType<typeof makeSentence>;

function makeSentence(n: number, part: number, index: number, start: number, text: string) {
  return {
    id: sentenceId(n),
    part,
    index,
    text,
    speaker: null,
    start_ms: start,
    end_ms: start + 2000,
    question_numbers: [n],
  };
}

function gatewayWith(extra: (sentences: Sentence[]) => Sentence[] = (s) => s) {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.learning.transcript = {
    section_id: SECTION_ID,
    audio: [
      {
        part: 1,
        url: "https://media.test/p1.mp3?sig=x",
        expires_at: "2099-01-01T00:00:00Z",
        duration_ms: 480_000,
      },
      {
        part: 2,
        url: "https://media.test/p2.mp3?sig=x",
        expires_at: "2099-01-01T00:00:00Z",
        duration_ms: 480_000,
      },
    ],
    sentences: extra([
      makeSentence(1, 1, 0, 12_000, TEXTS[0] ?? ""),
      makeSentence(2, 1, 1, 16_000, TEXTS[1] ?? ""),
      makeSentence(3, 1, 2, 20_000, TEXTS[2] ?? ""),
      makeSentence(4, 2, 0, 5_000, "Part two starts here."),
    ]),
  };
  return gateway;
}

let audio: FakeAudioControl;
function open(gateway = gatewayWith(), options: { path?: string; theme?: "dark" | "light" } = {}) {
  const view = renderApp({
    gateway,
    path: options.path ?? page,
    language: "en",
    ...(options.theme === undefined ? {} : { theme: options.theme }),
  });
  return { ...view, gateway };
}

const hidden = (n: number) => en("tool.hiddenSentence", { n });
const first = () => {
  const element = audio.elements[0];
  if (element === undefined) {
    throw new Error("no audio element");
  }
  return element;
};

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  audio = installFakeAudio();
  Object.defineProperty(navigator, "onLine", { value: true, configurable: true });
});
afterEach(() => {
  cleanup();
  audio.restore();
});

describe("text and settings", () => {
  test("f03_r02_sentence_tool_hides_text_by_default_and_remembers", async () => {
    const user = userEvent.setup();
    open();
    await screen.findByRole("button", { name: hidden(1) });
    expect(screen.queryByText(TEXTS[0] ?? "")).toBeNull();
    await user.click(screen.getByRole("checkbox", { name: en("tool.showText") }));
    expect(await screen.findByText(TEXTS[0] ?? "")).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText(en("tool.speed")), "0.5");
    expect(JSON.parse(localStorage.getItem(TOOL_SETTINGS_KEY) ?? "{}")).toEqual({
      showText: true,
      rate: 0.5,
    });
    cleanup();
    open();
    expect(await screen.findByText(TEXTS[0] ?? "")).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: en("tool.showText") })).toBeChecked();
    expect(screen.getByLabelText(en("tool.speed"))).toHaveValue("0.5");
    const stored = JSON.stringify(Object.entries(localStorage));
    for (const text of TEXTS) {
      expect(stored).not.toContain(text);
    }
  });

  test("f03_r02_transcript_and_links_stay_in_memory", async () => {
    const user = userEvent.setup();
    const view = open();
    await user.click(await screen.findByRole("checkbox", { name: en("tool.showText") }));
    await user.click(await screen.findByRole("button", { name: new RegExp(TEXTS[1] ?? "") }));
    await view.router.navigate("/library");
    const stored =
      JSON.stringify(Object.entries(localStorage)) + JSON.stringify(Object.entries(sessionStorage));
    for (const text of [...TEXTS, "media.test", "sig=x"]) {
      expect(stored).not.toContain(text);
    }
    for (const database of await indexedDB.databases()) {
      expect(database.name ?? "").not.toMatch(/transcript|sentence/i);
    }
  });

  test("f03_r02_translation_switch_only_when_there_is_a_translation", async () => {
    const user = userEvent.setup();
    open();
    await screen.findByRole("button", { name: hidden(1) });
    expect(screen.queryByRole("checkbox", { name: en("tool.showTranslation") })).toBeNull();
    cleanup();
    open(
      gatewayWith((sentences) =>
        sentences.map((s, at) =>
          at === 0
            ? { ...s, translation: { vi: "Thu vien mo cua luc chin gio.", en: "English line." } }
            : at === 1
              ? { ...s, translation: { vi: "Chi co ban tieng Viet." } }
              : s,
        ),
      ),
    );
    await user.click(await screen.findByRole("checkbox", { name: en("tool.showTranslation") }));
    expect(await screen.findByText("English line.")).toBeInTheDocument();
    expect(screen.getByText("Chi co ban tieng Viet.")).toBeInTheDocument();
    expect(screen.queryByText("Thu vien mo cua luc chin gio.")).toBeNull();
  });
});

describe("playing", () => {
  test("f03_r02_play_one_sentence_and_repeat", async () => {
    const user = userEvent.setup();
    open();
    await user.click(await screen.findByRole("button", { name: hidden(2) }));
    await waitFor(() => {
      expect(first().paused).toBe(false);
    });
    expect(first().currentTime).toBeCloseTo(16);
    await user.click(screen.getByRole("button", { name: en("tool.repeatOff") }));
    expect(screen.getByRole("button", { name: en("tool.repeatOn") })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    first().at(18.01);
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(16);
    });
    expect(first().paused).toBe(false);
    await user.click(screen.getByRole("button", { name: en("tool.next") }));
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(20);
    });
    await user.click(screen.getByRole("button", { name: en("tool.previous") }));
    await user.click(screen.getByRole("button", { name: en("tool.previous") }));
    expect(screen.getByRole("button", { name: en("tool.previous") })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: hidden(4) }));
    expect(screen.getByRole("button", { name: en("tool.next") })).toBeDisabled();
  });

  test("f03_r02_ab_loop_across_sentences_in_one_part", async () => {
    const user = userEvent.setup();
    open();
    await user.click(await screen.findByRole("button", { name: hidden(1) }));
    await user.click(screen.getByRole("button", { name: en("tool.setA") }));
    await user.click(screen.getByRole("button", { name: hidden(3) }));
    await user.click(screen.getByRole("button", { name: en("tool.setB") }));
    expect(await screen.findByText(en("tool.looping"))).toBeInTheDocument();
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(12);
    });
    first().at(22.01);
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(12);
    });
    await user.click(screen.getByRole("button", { name: en("tool.clearLoop") }));
    expect(screen.queryByText(en("tool.looping"))).toBeNull();
    first().at(22.5);
    expect(first().currentTime).toBeCloseTo(22.5);
  });

  test("f03_r02_repeat_survives_clearing_the_ab_loop", async () => {
    const user = userEvent.setup();
    open();
    await user.click(await screen.findByRole("button", { name: hidden(2) }));
    await user.click(screen.getByRole("button", { name: en("tool.repeatOff") }));
    await user.click(screen.getByRole("button", { name: en("tool.setA") }));
    await user.click(screen.getByRole("button", { name: en("tool.setB") }));
    expect(await screen.findByText(en("tool.looping"))).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: en("tool.clearLoop") }));
    expect(screen.queryByText(en("tool.looping"))).toBeNull();
    expect(screen.getByRole("button", { name: en("tool.repeatOn") })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    first().at(18.01);
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(16);
    });
    expect(first().paused).toBe(false);
  });

  test("f03_r02_repeat_survives_choosing_a_sentence_after_an_ab_loop", async () => {
    const user = userEvent.setup();
    open();
    await user.click(await screen.findByRole("button", { name: hidden(1) }));
    await user.click(screen.getByRole("button", { name: en("tool.repeatOff") }));
    await user.click(screen.getByRole("button", { name: en("tool.setA") }));
    await user.click(screen.getByRole("button", { name: hidden(2) }));
    await user.click(screen.getByRole("button", { name: en("tool.setB") }));
    expect(await screen.findByText(en("tool.looping"))).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: hidden(3) }));
    expect(screen.queryByText(en("tool.looping"))).toBeNull();
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(20);
    });
    first().at(22.01);
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(20);
    });
    expect(first().paused).toBe(false);
  });

  test("f03_r02_repeat_off_stops_at_the_sentence_end", async () => {
    const user = userEvent.setup();
    open();
    await user.click(await screen.findByRole("button", { name: hidden(2) }));
    await user.click(screen.getByRole("button", { name: en("tool.repeatOff") }));
    await user.click(screen.getByRole("button", { name: en("tool.repeatOn") }));
    first().at(18.01);
    await waitFor(() => {
      expect(first().paused).toBe(true);
    });
  });

  test("f03_r02_ab_loop_refuses_points_in_different_parts", async () => {
    const user = userEvent.setup();
    open();
    await user.click(await screen.findByRole("button", { name: hidden(2) }));
    await user.click(screen.getByRole("button", { name: en("tool.setA") }));
    await user.click(screen.getByRole("button", { name: hidden(4) }));
    await user.click(screen.getByRole("button", { name: en("tool.setB") }));
    expect(await screen.findByRole("alert")).toHaveTextContent(en("tool.problem.DIFFERENT_PARTS"));
    expect(screen.queryByText(en("tool.looping"))).toBeNull();
  });
});

describe("keyboard", () => {
  test("f03_r02_keyboard_only_session", async () => {
    const user = userEvent.setup();
    open();
    await screen.findByRole("button", { name: hidden(1) });
    await user.keyboard("{ArrowDown}");
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(12);
    });
    await user.keyboard("{ArrowDown}");
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(16);
    });
    await user.keyboard("{ArrowUp}");
    await waitFor(() => {
      expect(first().currentTime).toBeCloseTo(12);
    });
    await user.keyboard("{ArrowRight}");
    expect(first().currentTime).toBeCloseTo(15);
    await user.keyboard("{ArrowLeft}");
    expect(first().currentTime).toBeCloseTo(12);
    const wasPaused = first().paused;
    await user.keyboard(" ");
    await waitFor(() => {
      expect(first().paused).toBe(!wasPaused);
    });
    await user.keyboard("[[");
    expect(screen.getByLabelText(en("tool.speed"))).toHaveValue("0.75");
    await user.keyboard("]");
    expect(screen.getByLabelText(en("tool.speed"))).toHaveValue("1");
    await user.keyboard("r");
    expect(screen.getByRole("button", { name: en("tool.repeatOn") })).toBeInTheDocument();
    await user.keyboard("a");
    await user.keyboard("{ArrowDown}{ArrowDown}b");
    expect(await screen.findByText(en("tool.looping"))).toBeInTheDocument();
    await user.keyboard("?");
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });

  test("f03_r02_keys_ignore_modifiers_and_stay_off_when_the_preference_is_off", async () => {
    const user = userEvent.setup();
    localStorage.setItem("learn-ielts.prefs.v1", JSON.stringify({ shortcuts: false }));
    open();
    await screen.findByRole("button", { name: hidden(1) });
    await user.keyboard("{ArrowDown}");
    await user.keyboard(" ");
    expect(audio.elements).toHaveLength(0);
    const play = screen.getByRole("button", { name: en("tool.play") });
    play.focus();
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(audio.elements).toHaveLength(1);
      expect(first().paused).toBe(false);
    });
  });

  test("f03_r02_keys_ignore_ctrl_combinations", async () => {
    const user = userEvent.setup();
    open();
    await screen.findByRole("button", { name: hidden(1) });
    await user.keyboard("{Control>}a{/Control}");
    expect(screen.getByRole("button", { name: en("tool.clearLoop") })).toBeDisabled();
    const help = screen.getByRole("button", { name: en("tool.keyHelp") });
    await user.click(help);
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Space")).toBeInTheDocument();
  });
});

describe("doubtful words and states", () => {
  const withDoubt = (sentences: Sentence[]) =>
    sentences.map((s, at) =>
      at === 0
        ? {
            ...s,
            words: [
              { text: "The", start_ms: 12_000, end_ms: 12_200, low_confidence: false },
              { text: "library", start_ms: 12_200, end_ms: 12_800, low_confidence: true },
              { text: "opens", start_ms: 12_800, end_ms: 13_200, low_confidence: false },
            ],
          }
        : s,
    );

  test("f03_r05_doubtful_words_are_marked_and_explained", async () => {
    const user = userEvent.setup();
    for (const theme of ["light", "dark"] as const) {
      cleanup();
      localStorage.setItem(TOOL_SETTINGS_KEY, JSON.stringify({ showText: true, rate: 1 }));
      const { container } = open(gatewayWith(withDoubt), { theme });
      const word = await screen.findByText("library", { selector: ".tool-word--doubtful" });
      expect(word).toHaveTextContent(en("tool.doubtfulWord"));
      expect(screen.getByText(en("tool.legend"))).toBeInTheDocument();
      expect(await violationsIn(container)).toEqual([]);
    }
    cleanup();
    localStorage.clear();
    open();
    await user.click(await screen.findByRole("checkbox", { name: en("tool.showText") }));
    await screen.findByText(TEXTS[0] ?? "");
    expect(screen.queryByText(en("tool.legend"))).toBeNull();
  });

  test("f03_r05_no_transcript_turns_the_tool_off", async () => {
    const gateway = gatewayWith();
    gateway.learning.transcriptFailure = { status: 404, code: "NO_TRANSCRIPT" };
    open(gateway);
    expect(await screen.findByText(en("gate.noTranscript"))).toBeInTheDocument();
    expect(screen.getByRole("link", { name: en("gate.toLibrary") })).toHaveAttribute(
      "href",
      "/library",
    );
    expect(screen.queryByRole("button", { name: en("tool.play") })).toBeNull();
  });

  test("f03_r05_exam_open_not_found_system_and_offline_states", async () => {
    const exam = gatewayWith();
    exam.learning.transcriptFailure = { status: 409, code: "EXAM_IN_PROGRESS" };
    open(exam);
    expect(await screen.findByText(en("gate.examInProgress"))).toBeInTheDocument();
    cleanup();

    const missing = gatewayWith();
    missing.learning.transcriptFailure = { status: 404, code: "NOT_FOUND" };
    open(missing);
    expect(await screen.findByText(enApp("notFound.message"))).toBeInTheDocument();
    cleanup();

    const broken = gatewayWith();
    broken.learning.transcriptFailure = { status: 500, code: "INTERNAL" };
    open(broken);
    expect(await screen.findByText(enApp("states.systemTitle"))).toBeInTheDocument();
    cleanup();

    const offline = gatewayWith();
    offline.offline = true;
    Object.defineProperty(navigator, "onLine", { value: false, configurable: true });
    open(offline);
    expect(await screen.findByText(enApp("states.offline"))).toBeInTheDocument();
    expect(await screen.findByText(enApp("states.networkTitle"))).toBeInTheDocument();
  });

  test("f13_r08_the_tool_passes_axe_while_loading_and_loaded", async () => {
    const gateway = gatewayWith();
    gateway.delayMs = 30;
    const { container } = open(gateway);
    expect(await violationsIn(container)).toEqual([]);
    await screen.findByRole("button", { name: hidden(1) });
    expect(await violationsIn(container)).toEqual([]);
  });
});

describe("f07_r18_a_phrase_is_saved_from_the_lesson", () => {
  const SUGGEST = "GET /api/v1/collocations/suggestions";
  const vocab = i18n.getFixedT("en", "collocations");
  const saveName = vocab("lessons.save", { phrase: "bring your passport" });
  const CREDIT = "DANTE (Lexical Computing), CC BY 4.0";
  const suggested = (section: string) => ({
    pending: false,
    attribution: CREDIT,
    items: [
      {
        phrase: "bring your passport",
        pattern: "verb_noun" as const,
        meaning_vi: "mang",
        l1_match: "same" as const,
        evidence: TEXTS[1] ?? "",
        source_ref: { section_id: section, sentence_id: sentenceId(2) },
        flags: [],
      },
    ],
  });
  const showText = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.click(await screen.findByRole("checkbox", { name: en("tool.showText") }));
  };

  test("only under its sentence, and only while the text shows", async () => {
    const user = userEvent.setup();
    const gateway = gatewayWith();
    gateway.collocations.suggestions = [suggested(SECTION_ID)];
    const { container } = open(gateway);
    await waitFor(() => {
      expect(gateway.count(SUGGEST)).toBe(1);
    });
    expect(screen.queryByRole("button", { name: saveName })).toBeNull();
    expect(screen.queryByText(CREDIT)).toBeNull();
    await showText(user);
    const button = await screen.findByRole("button", { name: saveName });
    expect(button.closest("li")).toHaveTextContent(TEXTS[1] ?? "");
    // Once, under the list and not inside a sentence.
    expect(screen.getByText(CREDIT).closest("li")).toBeNull();
    expect(await violationsIn(container)).toEqual([]);
    await user.click(button);
    expect(await screen.findByText(vocab("lessons.saved"))).toBeInTheDocument();
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByText(vocab("lessons.saved")));
    });
    expect(screen.getByText(CREDIT)).toBeInTheDocument();
    await user.click(screen.getByRole("checkbox", { name: en("tool.showText") }));
    expect(screen.queryByText(CREDIT)).toBeNull();
    // Showing the text again does not move the focus to what was saved earlier.
    await user.click(screen.getByRole("checkbox", { name: en("tool.showText") }));
    expect(screen.getByRole("checkbox", { name: en("tool.showText") })).toHaveFocus();
    expect(gateway.collocations.created).toMatchObject([
      { phrase: "bring your passport", source_kind: "listening", section_id: SECTION_ID },
    ]);
  });

  test("another section gets no button", async () => {
    const user = userEvent.setup();
    const gateway = gatewayWith();
    gateway.collocations.suggestions = [suggested("0192e1b4-2a6d-7c80-8f44-6b7a9c7a0009")];
    open(gateway);
    await showText(user);
    await screen.findByText(TEXTS[1] ?? "");
    await waitFor(() => {
      expect(gateway.count(SUGGEST)).toBe(1);
    });
    expect(screen.queryByRole("button", { name: saveName })).toBeNull();
    expect(screen.queryByText(CREDIT)).toBeNull();
  });

  test.each([
    [500, "INTERNAL"],
    [409, "EXAM_IN_PROGRESS"],
  ])("suggestions answering %i leave the tool as it is", async (status, code) => {
    const user = userEvent.setup();
    const gateway = gatewayWith();
    gateway.script(SUGGEST, { status, code });
    open(gateway);
    await showText(user);
    expect(await screen.findByText(TEXTS[1] ?? "")).toBeInTheDocument();
    await waitFor(() => {
      expect(gateway.count(SUGGEST)).toBe(1);
    });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("button", { name: saveName })).toBeNull();
  });

  test("a failed save says so next to the button", async () => {
    const user = userEvent.setup();
    const gateway = gatewayWith();
    gateway.collocations.suggestions = [suggested(SECTION_ID)];
    gateway.script("POST /api/v1/collocations", "network");
    open(gateway);
    await showText(user);
    await user.click(await screen.findByRole("button", { name: saveName }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(vocab("lessons.saveFailed"));
    expect(screen.getByRole("button", { name: saveName })).toBeEnabled();
  });
});
