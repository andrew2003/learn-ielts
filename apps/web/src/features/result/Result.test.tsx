import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test } from "vitest";

import "../../test/idb";
import type { AttemptResult } from "../../api/practice";
import { DEFAULT_ME, FakeGateway } from "../../test/fake-gateway";
import { ATTEMPT_ID, fillQuestions } from "../../test/fake-practice";
import { violationsIn } from "../../test/a11y";
import { renderApp } from "../../test/render-app";
import { viText } from "../../test/vi";
import { RESULT_WAIT } from "./use-result";

const wait = RESULT_WAIT.maxMs;
afterEach(() => {
  RESULT_WAIT.maxMs = wait;
});

function open(
  options: {
    state?: "graded" | "submitted" | "expired" | "listening";
    shape?: (base: AttemptResult) => AttemptResult;
    unavailable?: number;
    path?: string;
  } = {},
) {
  const gateway = new FakeGateway({ signedIn: true });
  const record = gateway.practice.seed({
    id: ATTEMPT_ID,
    owner: DEFAULT_ME.id,
    state: options.state ?? "graded",
    questions: fillQuestions(40),
  });
  if (options.shape !== undefined) {
    record.shapeResult = options.shape;
  }
  record.resultUnavailable = options.unavailable ?? 0;
  const view = renderApp({
    gateway,
    path: options.path ?? `/attempts/${ATTEMPT_ID}/result`,
    language: "en",
  });
  return { ...view, gateway, record };
}

const withoutBand = (base: AttemptResult): AttemptResult => {
  const copy = { ...base };
  delete copy.band;
  delete copy.band_estimate;
  return copy;
};

describe("result page", () => {
  test("f02_r10_result_shows_score_band_label_and_every_answer", async () => {
    open({
      shape: (base) => ({
        ...base,
        raw: 22,
        flags: ["INTERRUPTED", "TIMED_OUT"],
        questions: base.questions.map((row) =>
          row.number === 19 || row.number === 20
            ? {
                ...row,
                group: {
                  id: "0192f9a0-7c3e-7b52-9a10-3d5e8f7a0001",
                  questions: [19, 20],
                  accepted_set: ["a", "b"],
                  order: "any" as const,
                },
              }
            : row,
        ),
      }),
    });
    expect(await screen.findByText("22 of 40 correct")).toBeInTheDocument();
    expect(screen.getByText("Estimated band 5.0")).toBeInTheDocument();
    expect(screen.getByText("Estimate")).toBeInTheDocument();
    expect(
      screen.getByText("The real band depends on the test; this is an estimate."),
    ).toBeInTheDocument();
    expect(screen.getByText("Interrupted")).toBeInTheDocument();
    expect(
      screen.getByText("Time ran out and the exam was submitted for you."),
    ).toBeInTheDocument();
    expect(document.querySelectorAll(".result-row")).toHaveLength(40);
    expect(screen.getAllByRole("heading", { level: 2, name: /^Part \d$/ })).toHaveLength(4);
    const wrong = document.querySelector('.result-row[data-correct="false"]') as HTMLElement;
    expect(wrong).toHaveTextContent("Incorrect");
    expect(wrong).toHaveTextContent("Right answer: answer 2");
    expect(wrong).toHaveTextContent("No answer");
    const first = document.querySelectorAll(".result-row")[0] as HTMLElement;
    expect(first).toHaveTextContent("Correct");
    expect(first).toHaveTextContent("Evidence: Evidence for 1");
    expect(first).toHaveTextContent("Audio 01:05 to 01:11");
    const noTimes = document.querySelectorAll(".result-row")[3] as HTMLElement;
    expect(noTimes).toHaveTextContent("Evidence for 4");
    expect(noTimes).not.toHaveTextContent("Audio");
    expect(screen.getAllByText("Questions 19 and 20: either order")).toHaveLength(1);
  });

  test("f02_r21_result_without_band_shows_only_the_score", async () => {
    const a = open({
      shape: (base) => ({ ...base, flags: ["INCOMPLETE_TEST"] }),
    });
    expect(
      await screen.findByText("This test is incomplete, so no band is shown."),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Estimated band/)).toBeNull();
    a.unmount();

    const b = open({ shape: (base) => ({ ...withoutBand(base), band_note: "BELOW_4" }) });
    expect(await screen.findByText("Below 4.0 (estimate)")).toBeInTheDocument();
    expect(screen.queryByText(/Estimated band/)).toBeNull();
    b.unmount();

    open({ shape: withoutBand });
    expect(await screen.findByText("20 of 40 correct")).toBeInTheDocument();
    expect(screen.queryByText(/band/i)).toBeNull();
    expect(screen.queryByText("Estimate")).toBeNull();
  });

  test("f02_r04_a_group_attempt_has_no_band", async () => {
    const group = open({
      shape: (base) => ({ ...base, band: 7, band_note: "BELOW_4", flags: ["GROUP_SELECTION"] }),
    });
    expect(
      await screen.findByText("This was part of a section, so there is no band."),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Estimated band/)).toBeNull();
    expect(screen.queryByText(/Below 4/)).toBeNull();
    expect(screen.queryByText("Estimate")).toBeNull();
    group.unmount();

    open({ shape: (base) => ({ ...base, band: 7, flags: [] }) });
    expect(await screen.findByText(/Estimated band/)).toBeInTheDocument();
    expect(screen.queryByText("This was part of a section, so there is no band.")).toBeNull();
  });

  test("f02_r10_result_waits_while_grading_and_handles_not_submitted", async () => {
    const waiting = open({ unavailable: 2 });
    expect(await screen.findByText("Your answers are being checked")).toBeInTheDocument();
    expect(await screen.findByText("20 of 40 correct", {}, { timeout: 8000 })).toBeInTheDocument();
    expect(waiting.gateway.count(`GET /api/v1/attempts/${ATTEMPT_ID}/result`)).toBe(3);
    waiting.unmount();

    const open1 = open({ state: "listening" });
    expect(await screen.findByText("This exam was not submitted")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back to the library" })).toHaveAttribute(
      "href",
      "/library",
    );
    expect(await screen.findByRole("link", { name: "Back to the exam" })).toHaveAttribute(
      "href",
      `/exam/${ATTEMPT_ID}`,
    );
    open1.unmount();

    const gone = open({ state: "expired" });
    gone.gateway.script(`GET /api/v1/attempts/${ATTEMPT_ID}/result`, {
      status: 409,
      code: "NOT_SUBMITTED",
    });
    expect(await screen.findByText("This exam was not submitted")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Back to the exam" })).toBeNull();
    gone.unmount();

    open({ path: "/attempts/0192f9a0-7c3e-7b52-9a10-3d5e8f1a9999/result" });
    expect(await screen.findByText("Page not found")).toBeInTheDocument();
  }, 20_000);

  test("f02_r10_result_gives_a_retry_after_the_wait", async () => {
    RESULT_WAIT.maxMs = 1500;
    open({ unavailable: 3 });
    const retry = await screen.findByRole("button", { name: "Try again" }, { timeout: 8000 });
    expect(screen.getByText(/still being checked/)).toBeInTheDocument();
    await userEvent.setup().click(retry);
    expect(await screen.findByText("20 of 40 correct")).toBeInTheDocument();
  }, 20_000);

  test("f02_r08_result_lists_highlighted_words", async () => {
    const a = open({ shape: (base) => ({ ...base, highlighted_words: ["curator"] }) });
    expect(await screen.findByText("Words you highlighted during the exam")).toBeInTheDocument();
    expect(screen.getByText("curator")).toBeInTheDocument();
    a.unmount();
    open();
    await screen.findByText("20 of 40 correct");
    expect(screen.queryByText("Words you highlighted during the exam")).toBeNull();
  });

  test("f02_r10_result_filter_shows_only_wrong_answers_and_is_keyboard_usable", async () => {
    const user = userEvent.setup();
    const rig = open();
    await screen.findByText("20 of 40 correct");
    expect(await violationsIn(rig.container)).toEqual([]);
    const box = screen.getByRole("checkbox", { name: "Show only wrong answers" });
    for (let i = 0; i < 30 && document.activeElement !== box; i += 1) {
      await user.tab();
    }
    expect(box).toHaveFocus();
    await user.keyboard(" ");
    await waitFor(() => {
      expect(document.querySelectorAll(".result-row")).toHaveLength(20);
    });
    expect(document.querySelectorAll('.result-row[data-correct="true"]')).toHaveLength(0);
    expect(await violationsIn(rig.container)).toEqual([]);
  });

  test("f02_r10_result_texts_exist_in_vietnamese", async () => {
    open();
    await screen.findByText("20 of 40 correct");
    const gateway = new FakeGateway({ signedIn: true });
    gateway.practice.seed({ id: ATTEMPT_ID, owner: DEFAULT_ME.id, state: "graded" });
    renderApp({ gateway, path: `/attempts/${ATTEMPT_ID}/result`, language: "vi" });
    expect(
      await screen.findByText(viText("score", "result", { raw: 20, max: 40 })),
    ).toBeInTheDocument();
  });
});

describe("result page of a practice attempt", () => {
  test("f02_r02_result_page_for_practice_still_open_links_back", async () => {
    const view = open({ state: "listening" });
    view.gateway.practice.attempt().state = "practicing";
    view.gateway.practice.attempt().practice = {
      reveal: "at_end",
      timerMs: undefined,
      revealed: [],
    };
    expect(await screen.findByRole("link", { name: "Back to the practice" })).toHaveAttribute(
      "href",
      `/practice/${ATTEMPT_ID}`,
    );
  });

  test("f02_r02_result_page_for_practice_diagnose_button_and_quiet_retry", async () => {
    const view = open();
    view.gateway.learning.seedQueue(
      [
        {
          question_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
          number: 2,
          state: "pending",
          reasons: ["FIRST_TIME"],
        },
      ],
      3,
    );
    expect(await screen.findByRole("link", { name: "Diagnose my mistakes (4)" })).toHaveAttribute(
      "href",
      `/attempts/${ATTEMPT_ID}/diagnosis`,
    );
  });

  test("f02_r02_result_page_for_practice_queue_error_shows_a_quiet_retry", async () => {
    const view = open();
    view.gateway.script(`GET /api/v1/attempts/${ATTEMPT_ID}/diagnoses`, {
      status: 500,
      code: "INTERNAL",
    });
    expect(
      await screen.findByRole("button", { name: /Could not load the mistakes/ }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: /Diagnose my mistakes/ })).toBeNull();
  });
});
