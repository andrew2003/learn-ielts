import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import "../../test/idb";
import { ATTEMPT_ID, fillQuestions, openRoom, until } from "../../test/room-harness";
import { questionId } from "../../test/fake-practice";

const SUBMIT = `POST /api/v1/attempts/${ATTEMPT_ID}/submit`;
const RESPONSES = `PATCH /api/v1/attempts/${ATTEMPT_ID}/responses`;
const RESULT_PATH = `/attempts/${ATTEMPT_ID}/result`;

const input = (n: number) =>
  screen.getByRole("textbox", { name: new RegExp(`^Question ${String(n)}\\b`) });

/** All questions in Part 1, so every input is on screen. */
const onePart = (count: number) => fillQuestions(count).map((q) => ({ ...q, part: 1 }));

const open = async (options: Parameters<typeof openRoom>[0] = {}) => {
  const rig = openRoom({ state: "listening", remainingMs: 1_800_000, ...options });
  await screen.findByRole("heading", { name: "Part 1" });
  return rig;
};

const submitCalls = (rig: Awaited<ReturnType<typeof open>>) =>
  rig.gateway.calls.filter((c) => `${c.method} ${c.path}` === SUBMIT);

async function pressSubmit(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Submit" }));
  return screen.findByRole("dialog");
}

describe("submitting the exam", () => {
  test("f02_r16_submit_early_names_the_empty_questions", async () => {
    const user = userEvent.setup();
    const rig = await open({ questions: onePart(31) });
    for (let n = 1; n <= 31; n += 1) {
      if (![7, 12, 31].includes(n)) {
        fireEvent.change(input(n), { target: { value: `a${String(n)}` } });
      }
    }
    await user.click(screen.getByRole("button", { name: "Mark for review" }));
    const dialog = await pressSubmit(user);
    expect(within(dialog).getByText("3 questions have no answer: 7, 12, 31")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Keep working" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(submitCalls(rig)).toHaveLength(0);
    expect(rig.router.state.location.pathname).toBe(`/exam/${ATTEMPT_ID}`);
    expect(input(1)).toHaveValue("a1");
  });

  test("f02_r16_submit_dialog_names_the_marked_questions", async () => {
    const user = userEvent.setup();
    await open({ questions: onePart(12) });
    await user.click(input(5));
    await user.click(screen.getByRole("button", { name: "Mark for review" }));
    await user.click(input(9));
    await user.click(screen.getByRole("button", { name: "Mark for review" }));
    const dialog = await pressSubmit(user);
    expect(within(dialog).getByText("2 are marked for review: 5, 9")).toBeInTheDocument();
  });

  test("f02_r16_submit_confirm_sends_final_ops_once", async () => {
    const user = userEvent.setup();
    const rig = await open({ questions: onePart(12) });
    rig.gateway.script(
      RESPONSES,
      ...Array.from({ length: 10 }, () => ({ status: 503, code: "UNAVAILABLE" })),
    );
    fireEvent.change(input(1), { target: { value: "first" } });
    fireEvent.change(input(2), { target: { value: "second" } });
    const dialog = await pressSubmit(user);
    const confirm = within(dialog).getByRole("button", { name: "Submit" });
    fireEvent.click(confirm);
    fireEvent.click(confirm);
    await until(() => rig.router.state.location.pathname === RESULT_PATH);
    expect(rig.router.state.location.pathname).toBe(RESULT_PATH);
    const calls = submitCalls(rig);
    expect(calls).toHaveLength(1);
    const body = calls[0]?.body as { reason: string; final_ops: { question_id: string }[] };
    expect(body.reason).toBe("user");
    expect(body.final_ops.map((op) => op.question_id).sort()).toEqual(
      [questionId(1), questionId(2)].sort(),
    );
    expect(rig.gateway.practice.valueOf(questionId(1))).toBe("first");
    expect(rig.gateway.practice.valueOf(questionId(2))).toBe("second");
  });

  test("f02_r16_submit_failure_keeps_the_exam_and_retries_with_the_same_key", async () => {
    const user = userEvent.setup();
    const rig = await open({ questions: onePart(12) });
    rig.gateway.script(SUBMIT, { status: 503, code: "UNAVAILABLE" });
    fireEvent.change(input(1), { target: { value: "kept" } });
    let dialog = await pressSubmit(user);
    await user.click(within(dialog).getByRole("button", { name: "Submit" }));
    expect(
      await screen.findByText("Could not submit. Your answers are saved. Try again."),
    ).toBeInTheDocument();
    expect(input(1)).toHaveValue("kept");
    expect(rig.router.state.location.pathname).toBe(`/exam/${ATTEMPT_ID}`);
    dialog = await pressSubmit(user);
    await user.click(within(dialog).getByRole("button", { name: "Submit" }));
    await until(() => rig.router.state.location.pathname === RESULT_PATH);
    expect(rig.router.state.location.pathname).toBe(RESULT_PATH);
    const keys = submitCalls(rig).map((c) => c.key);
    expect(keys).toHaveLength(2);
    expect(keys[0]).not.toBeNull();
    expect(keys[0]).toBe(keys[1]);
  });

  test("f02_r16_submit_in_listening_warns_that_the_audio_stops", async () => {
    const user = userEvent.setup();
    const listening = await open({ questions: onePart(12) });
    let dialog = await pressSubmit(user);
    expect(
      within(dialog).getByText("The audio will stop and cannot be played again."),
    ).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Keep working" }));
    listening.unmount();

    await open({
      state: "review_2min",
      remainingMs: 100_000,
      attemptId: "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b09",
      questions: onePart(12),
    });
    dialog = await pressSubmit(user);
    expect(within(dialog).queryByText(/audio will stop/)).toBeNull();
  });

  test("f02_r16_submit_section_locked_goes_to_the_result", async () => {
    const user = userEvent.setup();
    const rig = await open({ questions: onePart(12) });
    rig.gateway.script(SUBMIT, { status: 409, code: "SECTION_LOCKED" });
    rig.gateway.practice.setState("expired");
    const dialog = await pressSubmit(user);
    await user.click(within(dialog).getByRole("button", { name: "Submit" }));
    await until(() => rig.router.state.location.pathname === RESULT_PATH);
    expect(rig.router.state.location.pathname).toBe(RESULT_PATH);
    expect(screen.queryByText(/Could not submit/)).toBeNull();
  });

  test("f02_r16_submit_button_is_only_in_the_exam_and_review_phases", async () => {
    const rig = openRoom({ state: "sound_check" });
    await screen.findByRole("heading", { name: /Sound check/ });
    expect(screen.queryByRole("button", { name: "Submit" })).toBeNull();
    rig.unmount();
  });

  test("f02_r10_room_closed_by_server_goes_to_result", async () => {
    const first = openRoom({ state: "expired" });
    await until(() => first.router.state.location.pathname === RESULT_PATH);
    expect(first.router.state.location.pathname).toBe(RESULT_PATH);
    first.unmount();
    const second = openRoom({
      state: "submitted",
      attemptId: "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b0a",
    });
    const path = "/attempts/0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b0a/result";
    await until(() => second.router.state.location.pathname === path);
    expect(second.router.state.location.pathname).toBe(path);
  });

  test("f02_r10_unknown_closed_state_keeps_the_closed_panel", async () => {
    const rig = await open({ questions: onePart(12) });
    rig.gateway.script(RESPONSES, { status: 409, code: "ALREADY_SUBMITTED" });
    fireEvent.change(input(1), { target: { value: "late" } });
    fireEvent.blur(input(1));
    expect(
      await screen.findByRole("heading", { name: "Time is up or the exam was submitted." }),
    ).toBeInTheDocument();
    expect(rig.router.state.location.pathname).toBe(`/exam/${ATTEMPT_ID}`);
  });
});

describe("time is up", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  test("f02_r03_time_up_submits_with_timeout_and_last_answers", async () => {
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date", "performance"],
      now: new Date("2026-11-27T10:00:00Z"),
    });
    const advance = (ms: number) =>
      act(async () => {
        await vi.advanceTimersByTimeAsync(ms);
      });
    const rig = openRoom({ state: "listening", remainingMs: 5000, questions: onePart(12) });
    await vi.waitFor(
      () => {
        expect(screen.getByRole("heading", { name: "Part 1" })).toBeInTheDocument();
      },
      { timeout: 5000 },
    );
    rig.gateway.script(
      RESPONSES,
      ...Array.from({ length: 20 }, () => ({ status: 503, code: "UNAVAILABLE" })),
    );
    rig.gateway.script(SUBMIT, { status: 503, code: "UNAVAILABLE" });
    fireEvent.change(input(3), { target: { value: "last" } });
    await advance(4000);
    expect(submitCalls(rig)).toHaveLength(0);
    await advance(1900);
    await vi.waitFor(() => {
      expect(submitCalls(rig).length).toBeGreaterThanOrEqual(1);
    });
    const first = submitCalls(rig)[0]?.body as {
      reason: string;
      final_ops: { question_id: string; value: string }[];
    };
    expect(first.reason).toBe("timeout");
    expect(first.final_ops).toMatchObject([{ question_id: questionId(3), value: "last" }]);
    await advance(3100);
    await vi.waitFor(() => {
      expect(submitCalls(rig)).toHaveLength(2);
    });
    expect(rig.gateway.practice.valueOf(questionId(3))).toBe("last");
    await vi.waitFor(() => {
      expect(rig.router.state.location.pathname).toBe(RESULT_PATH);
    });
    await advance(10_000);
    expect(submitCalls(rig)).toHaveLength(2);
  });
});
