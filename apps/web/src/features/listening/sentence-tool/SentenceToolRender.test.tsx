import { act, cleanup, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createElement } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type * as Ui from "@learn-ielts/ui";

import "../../../test/idb";
import { installFakeAudio } from "../../../test/fake-audio";
import type { FakeAudioControl } from "../../../test/fake-audio";
import { FakeGateway } from "../../../test/fake-gateway";
import { SECTION_ID, sentenceId } from "../../../test/fake-learning";
import { renderApp } from "../../../test/render-app";
import { i18n } from "../../../i18n/setup";

const renders = vi.hoisted(() => ({ rows: 0, saves: 0, doubtful: "", save: "" }));

// Every sentence row holds one doubtful word, so its hidden note counts the renders of the row.
vi.mock("@learn-ielts/ui", async (original) => {
  const ui = await original<typeof Ui>();
  return {
    ...ui,
    Button: (props: Ui.ButtonProps) => {
      renders.saves += props.children === renders.save ? 1 : 0;
      return createElement(ui.Button, props);
    },
    VisuallyHidden: (props: Parameters<typeof ui.VisuallyHidden>[0]) => {
      renders.rows += props.children === renders.doubtful ? 1 : 0;
      return createElement(ui.VisuallyHidden, props);
    },
  };
});

const en = i18n.getFixedT("en", "listening");
let audio: FakeAudioControl;

beforeEach(() => {
  localStorage.clear();
  audio = installFakeAudio();
});
afterEach(() => {
  cleanup();
  audio.restore();
});

test("f07_r18_a_moving_position_renders_no_row_and_no_save_button_again", async () => {
  const user = userEvent.setup();
  renders.doubtful = en("tool.doubtfulWord");
  renders.save = i18n.getFixedT("en", "collocations")("lessons.save", { phrase: "desk fees" });
  const gateway = new FakeGateway({ signedIn: true });
  const texts = ["The library opens at nine.", "Fees are paid at the desk."];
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
    sentences: texts.map((text, at) => ({
      id: sentenceId(at + 1),
      part: 1,
      index: at,
      text,
      speaker: null,
      start_ms: 12_000 + at * 4000,
      end_ms: 14_000 + at * 4000,
      question_numbers: [at + 1],
      words: [
        {
          text,
          start_ms: 12_000 + at * 4000,
          end_ms: 14_000 + at * 4000,
          low_confidence: true,
        },
      ],
    })),
  };
  gateway.collocations.suggestions = [
    {
      pending: false,
      attribution: null,
      items: [
        {
          phrase: "desk fees",
          pattern: "noun_noun" as const,
          meaning_vi: "phi",
          l1_match: "same" as const,
          evidence: texts[1] ?? "",
          source_ref: { section_id: SECTION_ID, sentence_id: sentenceId(2) },
          flags: [],
        },
      ],
    },
  ];
  renderApp({ gateway, path: `/listening/sections/${SECTION_ID}`, language: "en" });
  await user.click(await screen.findByRole("checkbox", { name: en("tool.showText") }));
  await screen.findByRole("button", { name: renders.save });
  await user.click(screen.getByRole("button", { name: new RegExp(texts[0] ?? "") }));
  await act(async () => {
    await Promise.resolve();
  });
  const before = { rows: renders.rows, saves: renders.saves };
  expect(before.rows).toBeGreaterThan(0);
  expect(before.saves).toBeGreaterThan(0);
  for (const second of [12.2, 12.4, 12.6]) {
    act(() => {
      audio.elements[0]?.at(second);
    });
  }
  expect({ rows: renders.rows, saves: renders.saves }).toEqual(before);
});
