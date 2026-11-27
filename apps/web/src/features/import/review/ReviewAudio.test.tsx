import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { audioEnv } from "./audio-env";
import { clearPeakCache } from "./peaks";
import { violationsIn } from "../../../test/a11y";
import { installFakeAudio } from "../../../test/fake-audio";
import type { FakeAudioControl } from "../../../test/fake-audio";
import { FakeGateway } from "../../../test/fake-gateway";
import { renderApp } from "../../../test/render-app";
import { SOURCE_MS, makeModels, makeQuestion, seedPreview } from "../../../test/section-fixtures";
import { setViewport } from "../../../test/viewport";

let control: FakeAudioControl;

beforeEach(() => {
  setViewport(1280);
  control = installFakeAudio();
  clearPeakCache();
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  control.restore();
});

function setup(options: Parameters<typeof seedPreview>[1] = {}, cutStart?: number) {
  const gateway = new FakeGateway({ signedIn: true });
  const models = options.models ?? makeModels([1, 2, 3, 4]);
  if (cutStart !== undefined) {
    const first = models.get(1);
    if (first !== undefined) {
      first.start = cutStart;
    }
  }
  const id = seedPreview(gateway, { ...options, models });
  return { gateway, id, sections: gateway.content.sections };
}

function open(gateway: FakeGateway, id: string, language: "en" | "vi" = "en") {
  return renderApp({ path: `/import/${id}/preview`, gateway, language });
}

function handle(edge: "Cut start" | "Cut end") {
  return screen.getByRole("slider", { name: edge });
}

async function ready(gateway: FakeGateway) {
  await screen.findByRole("slider", { name: "Cut start" });
  await waitFor(() => {
    expect(gateway.content.sections.mediaCalls).toBeGreaterThan(0);
  });
  await waitFor(() => {
    expect(screen.getByRole("button", { name: "Play" })).toBeInTheDocument();
  });
}

test("f01_r06_drag_cut_try_apply_undo", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(1)] }, 5000);
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  expect(handle("Cut start")).toHaveAttribute("aria-valuenow", "5000");
  expect(screen.getByText("Cut: 0:05 to 10:00")).toBeInTheDocument();

  handle("Cut start").focus();
  await user.keyboard("{PageUp}");
  for (let n = 0; n < 5; n += 1) {
    await user.keyboard("{ArrowRight}");
  }
  expect(handle("Cut start")).toHaveAttribute("aria-valuenow", "20000");
  expect(handle("Cut start")).toHaveAttribute("aria-valuetext", "0:20");

  await user.click(screen.getByRole("button", { name: "Try the cut" }));
  const element = control.elements[0];
  expect(element?.currentTime).toBe(20);
  expect(element?.paused).toBe(false);
  expect(screen.getByRole("button", { name: "Stop" })).toBeInTheDocument();
  act(() => {
    element?.at(24);
  });
  expect(element?.currentTime).toBe(596);
  act(() => {
    element?.at(600);
  });
  expect(element?.paused).toBe(true);
  expect(screen.getByRole("button", { name: "Try the cut" })).toBeInTheDocument();
  expect(sections.editCalls).toHaveLength(0);

  await user.click(screen.getByRole("button", { name: "Apply cut" }));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect((sections.editCalls[0]?.body as { ops: unknown[] }).ops[0]).toMatchObject({
    op: "set_audio_cut",
    part: 1,
    start_ms: 20_000,
    end_ms: SOURCE_MS,
  });
  expect(await screen.findByText("Cut: 0:20 to 10:00")).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Undo last change" }));
  await waitFor(() => {
    expect(handle("Cut start")).toHaveAttribute("aria-valuenow", "5000");
  });
  expect(screen.getByText("Cut: 0:05 to 10:00")).toBeInTheDocument();
});

test("f01_r06_trial_stop_goes_back_at_once", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(1)] });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  await user.click(screen.getByRole("button", { name: "Try the cut" }));
  expect(control.elements[0]?.paused).toBe(false);
  await user.click(screen.getByRole("button", { name: "Stop" }));
  expect(control.elements[0]?.paused).toBe(true);
  expect(screen.getByRole("button", { name: "Try the cut" })).toBeInTheDocument();
});

test("f01_r06_reset_marks_goes_back_without_a_request", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(1)] }, 5000);
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  handle("Cut end").focus();
  await user.keyboard("{PageDown}");
  expect(handle("Cut end")).toHaveAttribute("aria-valuenow", String(SOURCE_MS - 10_000));
  await user.click(screen.getByRole("button", { name: "Reset marks" }));
  expect(handle("Cut end")).toHaveAttribute("aria-valuenow", String(SOURCE_MS));
  expect(sections.editCalls).toHaveLength(0);
});

test("f01_r06_cut_limits", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(1)] }, 5000);
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  handle("Cut start").focus();
  await user.keyboard("{Home}");
  expect(handle("Cut start")).toHaveAttribute("aria-valuenow", "0");
  await user.keyboard("{ArrowLeft}{PageDown}");
  expect(handle("Cut start")).toHaveAttribute("aria-valuenow", "0");
  await user.keyboard("{End}");
  expect(handle("Cut start")).toHaveAttribute("aria-valuenow", String(SOURCE_MS - 1000));
  await user.keyboard("{ArrowRight}{PageUp}");
  expect(handle("Cut start")).toHaveAttribute("aria-valuenow", String(SOURCE_MS - 1000));
  await user.keyboard("{Shift>}{ArrowLeft}{/Shift}");
  expect(handle("Cut start")).toHaveAttribute("aria-valuenow", String(SOURCE_MS - 1100));

  handle("Cut end").focus();
  await user.keyboard("{ArrowRight}{PageUp}");
  expect(handle("Cut end")).toHaveAttribute("aria-valuenow", String(SOURCE_MS));
  await user.keyboard("{Home}");
  expect(handle("Cut end")).toHaveAttribute("aria-valuenow", String(SOURCE_MS - 1000 - 100 + 1000));

  sections.editScripts.push({
    status: 422,
    code: "VALIDATION_FAILED",
    errors: [{ field: "ops[0].end_ms", code: "MARK_OUT_OF_RANGE" }],
  });
  await user.click(screen.getByRole("button", { name: "Apply cut" }));
  expect(await screen.findByText("A mark is outside the audio.")).toBeInTheDocument();
});

test("f01_r06_cut_handles_are_accessible", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(1)] }, 5000);
  open(gateway, id);
  await ready(gateway);
  const start = handle("Cut start");
  const end = handle("Cut end");
  expect(start).toHaveAttribute("aria-valuemin", "0");
  expect(start).toHaveAttribute("aria-valuemax", String(SOURCE_MS - 1000));
  expect(start).toHaveAttribute("aria-valuenow", "5000");
  expect(start).toHaveAttribute("aria-valuetext", "0:05");
  expect(end).toHaveAttribute("aria-valuetext", "10:00");
  expect(end).toHaveAttribute("aria-valuemin", "6000");
  expect(start).toHaveAttribute("tabindex", "0");
});

test("f01_r07_reading_time_hint_apply_and_dismiss", async () => {
  const { gateway, id, sections } = setup({
    questions: [makeQuestion(1)],
    warnings: [
      {
        code: "NO_READING_TIME",
        part: 1,
        suggestion: { op: "insert_silence", at_ms: 0, duration_ms: 30_000 },
      },
    ],
  });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  const text = "This part has no reading time. Add 30 s here?";
  expect(screen.getByText(text)).toBeInTheDocument();
  expect(screen.getByText("Nothing left to check")).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Not now" }));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect((sections.editCalls[0]?.body as { ops: unknown[] }).ops[0]).toMatchObject({
    op: "dismiss_hint",
    part: 1,
    code: "NO_READING_TIME",
  });
  expect(screen.queryByText(text)).not.toBeInTheDocument();

  await screen.findByText("Saved");
  await user.click(screen.getByRole("button", { name: "Undo last change" }));
  expect(await screen.findByText(text)).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Add" }));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(2);
  });
  const op = (sections.editCalls[1]?.body as { ops: Record<string, unknown>[] }).ops[0];
  expect(op).toMatchObject({ op: "insert_silence", part: 1, at_ms: 0, duration_ms: 30_000 });
  expect(op?.["op_id"]).toMatch(/^[0-9a-f-]{36}$/);
  expect(await screen.findByText("Silences: 30 s at 0:00")).toBeInTheDocument();
});

test("f01_r06_silence_form_limits", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(1)] });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  const length = screen.getByLabelText("Length of the silence (seconds)");
  for (const bad of ["0", "601", "2.5"]) {
    await user.clear(length);
    await user.type(length, bad);
    await user.click(screen.getByRole("button", { name: "Add silence" }));
    expect(await screen.findByText(/whole number of seconds from 1 to 600/)).toBeInTheDocument();
  }
  expect(sections.editCalls).toHaveLength(0);
  await user.clear(length);
  await user.type(length, "3");
  await user.click(screen.getByRole("button", { name: "Add silence" }));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect((sections.editCalls[0]?.body as { ops: unknown[] }).ops[0]).toMatchObject({
    op: "insert_silence",
    part: 1,
    at_ms: 0,
    duration_ms: 3000,
  });
});

test("f01_r14_select_question_seeks_audio_not_plays", async () => {
  const { gateway, id } = setup({
    questions: [
      makeQuestion(12, {
        evidence: {
          text: "the tour starts near the library",
          start_ms: 184_200,
          end_ms: 188_900,
          align_score: 0.9,
        },
      }),
    ],
  });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  await user.click(screen.getByRole("button", { name: /Prompt of question 12/ }));
  await waitFor(() => {
    expect(screen.getByRole("radio", { name: "Part 2" })).toBeChecked();
  });
  expect(screen.getByTestId("audio-time")).toHaveTextContent("3:04 / 10:00");
  expect(screen.getByText("Evidence: the tour starts near the library")).toBeInTheDocument();
  expect(await screen.findByTestId("wave-evidence")).toBeInTheDocument();
  await waitFor(() => {
    expect(control.elements.at(-1)?.currentTime).toBeCloseTo(184.2);
  });
  const element = control.elements.at(-1);
  expect(element?.paused).toBe(true);
  expect(screen.getByRole("button", { name: "Play" })).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Play evidence" }));
  expect(element?.paused).toBe(false);
  act(() => {
    element?.at(188.95);
  });
  expect(element?.paused).toBe(true);
  expect(screen.getByTestId("audio-time")).toHaveTextContent("3:08 / 10:00");
});

test("f01_r14_evidence_in_cut_away_range", async () => {
  const { gateway, id } = setup(
    {
      questions: [
        makeQuestion(3, {
          evidence: { text: "early words", start_ms: 2000, end_ms: 4000, align_score: 0.8 },
        }),
      ],
    },
    5000,
  );
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  await user.click(screen.getByRole("button", { name: /Prompt of question 3/ }));
  expect(
    await screen.findByText("The sentence of question 3 is cut out of the audio."),
  ).toBeInTheDocument();
  expect(screen.getByTestId("audio-time")).toHaveTextContent("0:00 / 9:55");
  expect(screen.queryByRole("button", { name: "Play evidence" })).not.toBeInTheDocument();
});

test("f01_r06_part_without_audio", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(1)], audioParts: [1, 2, 3] });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  await user.click(screen.getByRole("radio", { name: "Part 4" }));
  expect(screen.getByText("No audio for this part.")).toBeInTheDocument();
  expect(screen.queryByRole("slider")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Apply cut" })).not.toBeInTheDocument();
});

test("f01_r06_speed_options", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(1)] });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  await user.click(screen.getByRole("button", { name: "Play" }));
  const element = control.elements[0];
  for (const speed of [0.5, 0.75, 1, 1.25, 1.5, 2]) {
    await user.click(screen.getByRole("radio", { name: `${String(speed)}×` }));
    expect(element?.playbackRate).toBe(speed);
  }
});

test("f01_r06_media_link_renewal", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const { gateway, id, sections } = setup({ questions: [makeQuestion(1)] });
  sections.mediaLifetimeMs = 30_000;
  open(gateway, id);
  await ready(gateway);
  const user = userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTime(ms) });
  await user.click(screen.getByRole("button", { name: "Play" }));
  const element = control.elements[0];
  act(() => {
    element?.at(12);
  });
  const before = element?.src;
  const calls = sections.mediaCalls;
  await act(async () => {
    await vi.advanceTimersByTimeAsync(20_000);
  });
  await waitFor(() => {
    expect(sections.mediaCalls).toBeGreaterThan(calls);
  });
  await waitFor(() => {
    expect(element?.src).not.toBe(before);
  });
  expect(element?.currentTime).toBeCloseTo(12, 0);
  expect(element?.paused).toBe(false);
});

test("f01_r06_long_file_has_no_waveform_but_plays", async () => {
  audioEnv.fetchAudio = () =>
    Promise.resolve(
      new Response(new Uint8Array(4), { headers: { "Content-Length": String(41 * 1024 * 1024) } }),
    );
  const { gateway, id } = setup({ questions: [makeQuestion(1)] });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  expect(await screen.findByText("Waveform is not shown for a long file.")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Play" }));
  expect(control.elements[0]?.paused).toBe(false);
  expect(handle("Cut start")).toBeInTheDocument();
});

test("f01_r06_failed_fetch_gives_the_same_plain_bar", async () => {
  audioEnv.fetchAudio = () => Promise.reject(new TypeError("blocked by CORS"));
  const { gateway, id } = setup({ questions: [makeQuestion(1)] });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  expect(await screen.findByText(/The waveform could not be loaded/)).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Play" }));
  expect(control.elements[0]?.paused).toBe(false);
});

test("f01_r06_links_failed_shows_retry", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(1)] });
  sections.mediaScripts.push({ status: 500, code: "INTERNAL" });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByRole("slider", { name: "Cut start" });
  expect(await screen.findByText("The audio could not be reached.")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Try again", description: "" }));
  await waitFor(() => {
    expect(screen.queryByText("The audio could not be reached.")).not.toBeInTheDocument();
  });
});

test("f01_r14_screen_a11y_and_i18n", async () => {
  for (const language of ["en", "vi"] as const) {
    for (const theme of ["light", "dark"] as const) {
      const { gateway, id } = setup({
        questions: [
          makeQuestion(1, { flags: ["NEEDS_CHECK_OCR"] }),
          makeQuestion(12, {
            evidence: { text: "words", start_ms: 1000, end_ms: 2000, align_score: 0.9 },
          }),
        ],
        warnings: [{ code: "NEEDS_CHECK_OCR", question: 1 }],
      });
      const view = renderApp({
        path: `/import/${id}/preview`,
        gateway,
        language,
        theme,
      });
      await screen.findAllByRole("slider");
      await waitFor(() => {
        expect(gateway.content.sections.mediaCalls).toBeGreaterThan(0);
      });
      expect(await violationsIn(view.container)).toEqual([]);
      for (const control of within(view.container).getAllByRole("button")) {
        expect(control.textContent + (control.getAttribute("aria-label") ?? "")).not.toBe("");
      }
      view.unmount();
    }
  }
});

test("f01_r14_preview_hides_nothing_else_it_never_prints_links", async () => {
  const spies = (["log", "debug", "info", "warn", "error"] as const).map((name) =>
    vi.spyOn(console, name).mockImplementation(() => undefined),
  );
  const { gateway, id } = setup({
    questions: [makeQuestion(1, { page_ref: { page: 2, bbox: [0.1, 0.1, 0.5, 0.2] } })],
  });
  open(gateway, id);
  const user = userEvent.setup();
  await ready(gateway);
  await user.click(screen.getByRole("button", { name: "Play" }));
  await user.click(screen.getByRole("button", { name: /Prompt of question 1/ }));
  const printed = spies.flatMap((spy) => spy.mock.calls.flat().map(String));
  expect(printed.filter((line) => line.includes("files.test"))).toEqual([]);
});
