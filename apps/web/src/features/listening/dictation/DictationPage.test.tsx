import { cleanup, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test } from "vitest";

import "../../../test/idb";
import { violationsIn } from "../../../test/a11y";
import { DEFAULT_ME, FakeGateway } from "../../../test/fake-gateway";
import { SECTION_ID, sentenceId } from "../../../test/fake-learning";
import { renderApp } from "../../../test/render-app";
import { i18n } from "../../../i18n/setup";
import { queueKey, readQueue } from "./queue";
import { levelKey } from "./level-store";

const en = i18n.getFixedT("en", "listening");
const page = `/listening/sections/${SECTION_ID}/dictation`;

function gatewayWithTranscript() {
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
    ],
    sentences: [
      {
        id: sentenceId(1),
        part: 1,
        index: 0,
        text: "The library opens at nine on weekdays.",
        speaker: null,
        start_ms: 12_400,
        end_ms: 15_100,
        question_numbers: [3],
      },
      {
        id: sentenceId(2),
        part: 1,
        index: 1,
        text: "Please bring your passport.",
        speaker: null,
        start_ms: 16_000,
        end_ms: 18_000,
        question_numbers: [4],
      },
    ],
  };
  return gateway;
}

function open(path = page, gateway = gatewayWithTranscript()) {
  const view = renderApp({ gateway, path, language: "en" });
  return { ...view, gateway };
}

function dump(storage: Storage): string {
  return Array.from({ length: storage.length }, (_v, i) => {
    const key = storage.key(i) ?? "";
    return `${key}=${storage.getItem(key) ?? ""}`;
  }).join("\n");
}

const sentenceOne = `?sentence=${sentenceId(1)}`;

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  Object.defineProperty(navigator, "onLine", { value: true, configurable: true });
});
afterEach(() => {
  Object.defineProperty(navigator, "onLine", { value: true, configurable: true });
});

describe("states", () => {
  test("f13_r08_screens_have_the_five_states_and_pass_axe_loading_then_list", async () => {
    const gateway = gatewayWithTranscript();
    gateway.delayMs = 30;
    const { container } = open(page, gateway);
    expect(await screen.findByRole("heading", { name: en("dictation.title") })).toBeInTheDocument();
    expect(await screen.findByText("Please bring your passport.")).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: en("dictation.partHeading", { part: 1 }) }),
    ).toBeInTheDocument();
    expect(await violationsIn(container)).toEqual([]);
  });

  test("f13_r08_screens_have_the_five_states_and_pass_axe_unknown_section_is_not_found", async () => {
    open(`/listening/sections/0192e1b4-2a6d-7c80-8f44-000000000999/dictation`);
    expect(
      await screen.findByText(i18n.getFixedT("en", "app")("notFound.message")),
    ).toBeInTheDocument();
  });

  test("f13_r08_screens_have_the_five_states_and_pass_axe_no_transcript_exam_lock_and_system_error", async () => {
    const gateway = gatewayWithTranscript();
    gateway.learning.transcriptFailure = { status: 404, code: "NO_TRANSCRIPT" };
    const first = open(page, gateway);
    expect(await screen.findByText(en("dictation.noTranscript"))).toBeInTheDocument();
    first.unmount();
    gateway.learning.transcriptFailure = { status: 409, code: "EXAM_IN_PROGRESS" };
    const second = open(page, gateway);
    expect(await screen.findByText(en("dictation.examInProgress"))).toBeInTheDocument();
    second.unmount();
    gateway.learning.transcriptFailure = { status: 500, code: "INTERNAL" };
    open(page, gateway);
    expect(await screen.findByRole("button", { name: "Try again" })).toBeInTheDocument();
  });

  test("f13_r08_screens_have_the_five_states_and_pass_axe_empty_transcript", async () => {
    const gateway = gatewayWithTranscript();
    if (gateway.learning.transcript !== null) {
      gateway.learning.transcript.sentences = [];
    }
    open(page, gateway);
    expect(await screen.findByText(en("dictation.empty"))).toBeInTheDocument();
  });

  test("f13_r08_screens_have_the_five_states_and_pass_axe_offline_banner", async () => {
    Object.defineProperty(navigator, "onLine", { value: false, configurable: true });
    open();
    expect(await screen.findByText(en("dictation.offline"))).toBeInTheDocument();
  });
});

describe("practice", () => {
  test("f03_r02_dictation_from_the_diagnosis_fix_opens_the_sentence_of_the_link", async () => {
    const { container } = open(`${page}${sentenceOne}`);
    expect(await screen.findByRole("button", { name: en("dictation.check") })).toBeInTheDocument();
    expect(screen.getByText("The")).toBeInTheDocument();
    expect(screen.queryByText("Please bring your passport.")).not.toBeInTheDocument();
    expect(await violationsIn(container)).toEqual([]);
  });

  test("f03_r13_levels_hide_the_right_words_on_screen", async () => {
    open(`${page}${sentenceOne}`);
    await screen.findByRole("button", { name: en("dictation.check") });
    expect(screen.queryByText("library")).not.toBeInTheDocument();
    expect(screen.queryByText("weekdays.")).not.toBeInTheDocument();
    expect(screen.getByText("opens")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("radio", { name: en("dictation.levelHalf") }));
    expect(screen.queryByText("nine")).not.toBeInTheDocument();
    expect(screen.getByText("The")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("radio", { name: en("dictation.levelFull") }));
    expect(screen.queryByText("The")).not.toBeInTheDocument();
    expect(screen.getByText(en("dictation.fullPrompt"))).toBeInTheDocument();
  });

  test("f03_r13_hints_in_order_and_counted", async () => {
    const { gateway } = open(`${page}${sentenceOne}`);
    const user = userEvent.setup();
    const field = await screen.findByLabelText(en("dictation.typeWords"));
    const hint = () => screen.getByRole("button", { name: /give me a hint/i });
    expect(screen.queryByText(/Misspelled|Missing/)).not.toBeInTheDocument();
    await user.click(hint());
    expect(screen.getByText(en("dictation.hintFirst", { value: "l… | w…" }))).toBeInTheDocument();
    expect(screen.queryByText(/weekdays/)).not.toBeInTheDocument();
    await user.click(hint());
    expect(
      screen.getByText(en("dictation.hintLength", { value: "· · · · · · · | · · · · · · · ·" })),
    ).toBeInTheDocument();
    await user.click(hint());
    expect(
      screen.getByText(en("dictation.hintWord", { value: "library | weekdays" })),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /give me a hint/i })).not.toBeInTheDocument();
    expect(screen.getByText(en("dictation.hintsDone"))).toBeInTheDocument();
    await user.type(field, "library weekend");
    await user.click(screen.getByRole("button", { name: en("dictation.check") }));
    expect(
      screen.getByText(/Misspelled: weekdays → weekend|Missing: weekdays/),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: en("dictation.save") }));
    await screen.findByText(en("dictation.saved"));
    expect(gateway.learning.dictations).toHaveLength(1);
    expect(gateway.learning.dictations[0]).toMatchObject({
      hints_used: 3,
      level: "words",
      section_id: SECTION_ID,
      sentence_id: sentenceId(1),
      input: "library weekend",
    });
  });

  test("f03_r13_a_hint_is_possible_before_check_and_not_after", async () => {
    open(`${page}${sentenceOne}`);
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(en("dictation.typeWords")), "library");
    await user.click(screen.getByRole("button", { name: /give me a hint/i }));
    await user.click(screen.getByRole("button", { name: en("dictation.check") }));
    expect(screen.queryByRole("button", { name: /give me a hint/i })).not.toBeInTheDocument();
  });

  test("f03_r13_changing_the_level_after_check_starts_the_sentence_again", async () => {
    const { gateway } = open(`${page}${sentenceOne}`);
    const user = userEvent.setup();
    const field = await screen.findByLabelText(en("dictation.typeWords"));
    await user.type(field, "library weekdays");
    await user.click(screen.getByRole("button", { name: /give me a hint/i }));
    await user.click(screen.getByRole("button", { name: en("dictation.check") }));
    expect(screen.getByText(/Result: 2 of 2 right/)).toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: en("dictation.levelHalf") }));
    expect(screen.queryByText(/Result:/)).not.toBeInTheDocument();
    expect(
      screen.queryByText(en("dictation.hintFirst", { value: "l… | w…" })),
    ).not.toBeInTheDocument();
    expect(screen.getByLabelText(en("dictation.typeWords"))).not.toHaveAttribute("readonly");
    await user.click(screen.getByRole("button", { name: en("dictation.check") }));
    await user.click(screen.getByRole("button", { name: en("dictation.save") }));
    await screen.findByText(en("dictation.saved"));
    expect(gateway.learning.dictations).toHaveLength(1);
    expect(gateway.learning.dictations[0]).toMatchObject({ level: "half", hints_used: 0 });
  });

  test("f13_r08_choosing_a_sentence_moves_the_focus_to_the_heading", async () => {
    open();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: /The library opens/ }));
    await screen.findByRole("button", { name: en("dictation.check") });
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
  });

  test("f13_r08_dictation_problems_have_a_way_out_and_loading_is_named", async () => {
    const gateway = gatewayWithTranscript();
    gateway.learning.transcriptFailure = { status: 409, code: "EXAM_IN_PROGRESS" };
    open(page, gateway);
    expect(await screen.findByRole("link", { name: en("dictation.toLibrary") })).toHaveAttribute(
      "href",
      "/library",
    );
    cleanup();
    gateway.learning.transcriptFailure = { status: 409, code: "NO_TRANSCRIPT" };
    open(page, gateway);
    expect(
      await screen.findByRole("link", { name: en("dictation.toLibrary") }),
    ).toBeInTheDocument();
  });

  test("f03_r13_level_defaults_follow_the_server_and_the_learner_can_override_on_the_page", async () => {
    const gateway = gatewayWithTranscript();
    gateway.learning.dictationAnswer = { next_level: "half", change: "raise" };
    open(`${page}${sentenceOne}`, gateway);
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(en("dictation.typeWords")), "library weekdays");
    await user.click(screen.getByRole("button", { name: en("dictation.check") }));
    await user.click(screen.getByRole("button", { name: en("dictation.save") }));
    await screen.findByText(en("dictation.saved"));
    expect(gateway.learning.dictations).toHaveLength(1);
    expect(JSON.parse(localStorage.getItem(levelKey(DEFAULT_ME.id)) ?? "{}")).toEqual({
      next: "half",
      choice: null,
    });
    await user.click(screen.getByRole("button", { name: en("dictation.next") }));
    expect(
      await screen.findByText(en("dictation.levelRaised", { level: en("dictation.levelHalf") })),
    ).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: en("dictation.levelHalf") })).toBeChecked();
    await user.click(screen.getByRole("button", { name: en("dictation.undo") }));
    expect(screen.getByRole("radio", { name: en("dictation.levelWords") })).toBeChecked();
  });

  test("f03_r21_save_dictation_once_and_offline_queue_on_the_page", async () => {
    const gateway = gatewayWithTranscript();
    const first = open(`${page}${sentenceOne}`, gateway);
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText(en("dictation.typeWords")), "library weekdays");
    await user.click(screen.getByRole("button", { name: en("dictation.check") }));
    gateway.script("POST /api/v1/listening/dictations", "network");
    await user.click(screen.getByRole("button", { name: en("dictation.save") }));
    expect(await screen.findByText(en("dictation.queued"))).toBeInTheDocument();
    const queued = readQueue(localStorage, DEFAULT_ME.id);
    expect(queued).toHaveLength(1);
    expect(localStorage.getItem(queueKey(DEFAULT_ME.id))).not.toBeNull();
    first.unmount();
    open(page, gateway);
    await waitFor(() => {
      expect(gateway.learning.dictations).toHaveLength(1);
    });
    expect(gateway.learning.dictations[0]?.["op_id"]).toBe(queued[0]?.body.op_id);
    await waitFor(() => {
      expect(readQueue(localStorage, DEFAULT_ME.id)).toEqual([]);
    });
  });

  test("f03_r02_transcript_is_never_stored_by_the_dictation_page", async () => {
    open(`${page}${sentenceOne}`);
    await screen.findByRole("button", { name: en("dictation.check") });
    const stored = dump(localStorage) + dump(sessionStorage);
    expect(stored).not.toContain("library");
    expect(stored).not.toContain("media.test");
  });

  test("f10_r08_dictation_level_follows_the_account_both_ways", async () => {
    const gateway = gatewayWithTranscript();
    gateway.identity.served = true;
    gateway.identity.settings = { ...gateway.identity.settings, dictation_level: "full" };
    open(`${page}${sentenceOne}`, gateway);
    const user = userEvent.setup();
    expect(await screen.findByRole("radio", { name: en("dictation.levelFull") })).toBeChecked();
    expect(JSON.parse(localStorage.getItem(levelKey(DEFAULT_ME.id)) ?? "{}")).toMatchObject({
      choice: "full",
    });
    await user.click(screen.getByRole("radio", { name: en("dictation.levelHalf") }));
    await waitFor(() => {
      expect(gateway.identity.settingsWrites).toEqual([{ dictation_level: "half" }]);
    });

    const automatic = gatewayWithTranscript();
    automatic.identity.served = true;
    localStorage.setItem(
      levelKey(DEFAULT_ME.id),
      JSON.stringify({ next: "words", choice: "half" }),
    );
    open(`${page}${sentenceOne}`, automatic);
    await waitFor(() => {
      expect(JSON.parse(localStorage.getItem(levelKey(DEFAULT_ME.id)) ?? "{}")).toMatchObject({
        choice: null,
      });
    });
  });
});
