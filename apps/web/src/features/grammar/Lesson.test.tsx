import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { makeExercise, makeLesson } from "../../test/fake-grammar";
import { CODE, gr, lessonGateway, open } from "./harness";

const SESSION = "0192e1b4-2a6d-7c80-8f44-6b7a9d0f0001";
const PATCH = `PATCH /api/v1/grammar/sessions/${SESSION}`;
const PATH = `/grammar/lesson/${CODE}`;

afterEach(() => {
  vi.useRealTimers();
});

const stepName = (step: string) =>
  screen.findByRole("heading", { level: 2, name: gr(`step.${step}`) });
const button = (name: string) => screen.getByRole("button", { name });

async function chooseAn(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("radio", { name: "an" }));
  await user.click(button(gr("exercise.check")));
}

function atStep(step: "examples" | "rule" | "practice" | "use" | "wrap_up"): FakeGateway {
  const gateway = lessonGateway();
  gateway.grammar.startStep = step;
  return gateway;
}

describe("examples and steps", () => {
  test("f08_r06_examples_from_your_work_come_first", async () => {
    const gateway = lessonGateway();
    gateway.grammar.lessons.set(
      CODE,
      makeLesson(CODE, {
        examples: [
          { sentence: "Plain one.", translation_vi: "Dich mot.", from_your_work: false },
          { sentence: "Mine one.", translation_vi: "Cua toi mot.", from_your_work: true },
          { sentence: "Plain two.", translation_vi: null, from_your_work: false },
          { sentence: "Mine two.", translation_vi: null, from_your_work: true },
        ],
      }),
    );
    open(PATH, gateway);
    await stepName("examples");
    const items = [...document.querySelectorAll(".grammar-list > li")];
    expect(items.map((item) => item.querySelector(".grammar-sentence")?.textContent)).toEqual([
      "Mine one.",
      "Mine two.",
      "Plain one.",
      "Plain two.",
    ]);
    expect(screen.getAllByText(gr("examples.fromYourWork"))).toHaveLength(2);
    expect(screen.queryByText("Dich mot.")).not.toBeInTheDocument();
    expect(screen.queryByText("Vi du mot.")).not.toBeInTheDocument();
  });

  test("f08_r06_the_vietnamese_translation_shows_for_a_vietnamese_explanation", async () => {
    const gateway = lessonGateway();
    open(PATH, gateway, "vi");
    expect(await screen.findByText("Vi du mot.")).toBeVisible();
  });

  test("f08_r01_the_lesson_has_five_steps_and_resumes", async () => {
    const user = userEvent.setup();
    const gateway = atStep("rule");
    const first = open(PATH, gateway);
    await stepName("rule");
    expect(
      screen.getByText(gr("lesson.stepOf", { current: 2, total: 5, name: gr("step.rule") })),
    ).toBeVisible();
    const items = within(screen.getByRole("list", { name: gr("lesson.steps") })).getAllByRole(
      "listitem",
    );
    expect(items).toHaveLength(5);
    expect(items[1]).toHaveAttribute("aria-current", "step");
    expect(screen.getByRole("progressbar", { name: gr("lesson.progress") })).toHaveAttribute(
      "aria-valuenow",
      "2",
    );
    expect(screen.getByText("The rule text.")).toBeVisible();
    expect(screen.getByRole("link", { name: "English Grammar" })).toHaveAttribute(
      "rel",
      "noopener noreferrer",
    );

    await user.click(button(gr("lesson.next")));
    await stepName("practice");
    expect(gateway.grammar.patches).toEqual([{ step: "practice" }]);
    expect(gateway.keys.at(-1)).toMatch(/^[0-9a-f-]{36}$/);
    await waitFor(() => {
      expect(screen.getByRole("heading", { level: 2, name: gr("step.practice") })).toHaveFocus();
    });
    await user.click(button(gr("lesson.back")));
    await stepName("rule");
    first.unmount();

    open(PATH, gateway);
    await stepName("rule");
    expect(gateway.grammar.started).toHaveLength(2);
  });

  test("f08_r01_a_failing_next_stays_on_the_step_with_a_message", async () => {
    const user = userEvent.setup();
    const gateway = atStep("rule");
    open(PATH, gateway);
    await stepName("rule");
    gateway.script(PATCH, { status: 422, code: "VALIDATION_FAILED" });
    await user.click(button(gr("lesson.next")));
    await waitFor(() => {
      expect(document.querySelector(".ui-notice--error")).not.toBeNull();
    });
    expect(screen.getByRole("heading", { level: 2, name: gr("step.rule") })).toBeVisible();
  });

  test("f08_r01_a_topic_in_preparation_is_not_an_error", async () => {
    const gateway = lessonGateway();
    gateway.grammar.lessons.clear();
    open(PATH, gateway);
    expect(await screen.findByText(gr("lesson.preparing"))).toBeVisible();
    expect(screen.getByRole("link", { name: gr("lesson.toMap") })).toHaveAttribute(
      "href",
      "/grammar/topics",
    );
    expect(document.querySelector("[data-state=error]")).toBeNull();
  });

  test("f08_r01_every_lesson_step_has_no_accessibility_violation", async () => {
    const gateway = lessonGateway();
    gateway.grammar.ownSentences = [makeExercise(11, "own_sentence")];
    for (const language of ["en", "vi"] as const) {
      for (const step of ["examples", "rule", "practice", "use", "wrap_up"] as const) {
        gateway.grammar.sessions.length = 0;
        gateway.grammar.startStep = step;
        const view = open(PATH, gateway, language);
        await screen.findByRole("heading", { level: 2 });
        await screen.findByRole("progressbar");
        await new Promise((resolve) => setTimeout(resolve, 20));
        expect(await violationsIn(view.container)).toEqual([]);
        view.unmount();
      }
    }
  });
});

describe("practice", () => {
  test("f08_r01_no_answer_key_is_in_the_page_before_answering", async () => {
    const user = userEvent.setup();
    const gateway = atStep("practice");
    open(PATH, gateway);
    await screen.findByRole("radio", { name: "an" });
    const held = gateway.grammar.sessions[0];
    const body = JSON.stringify(held === undefined ? {} : gateway.grammar.view(held));
    expect(body).not.toMatch(/"accepted"|"explanation"|"correct"/);
    expect(document.body.textContent).not.toContain("Because choose_answer 1");
    expect(screen.queryByText(/^Answer:/)).not.toBeInTheDocument();

    await chooseAn(user);
    expect(await screen.findByText("Because choose_answer 1")).toBeVisible();
    expect(screen.getByText(gr("exercise.accepted", { answers: "an" }))).toBeVisible();
    expect(screen.getByText(gr("exercise.correct"))).toBeVisible();
  });

  test("f08_r01_practice_needs_every_answer_before_next", async () => {
    const user = userEvent.setup();
    const gateway = atStep("practice");
    open(PATH, gateway);
    expect(await screen.findByText(gr("practice.counter", { current: 1, total: 3 }))).toBeVisible();
    expect(button(gr("lesson.next"))).toBeDisabled();

    await user.click(screen.getByRole("radio", { name: "an" }));
    const check = button(gr("exercise.check"));
    await user.dblClick(check);
    await waitFor(() => {
      expect(button(gr("lesson.next"))).toBeEnabled();
    });
    expect(gateway.grammar.answered).toHaveLength(1);
    expect(button(gr("lesson.next"))).toHaveFocus();
    await user.keyboard("{Enter}");

    expect(await screen.findByText(gr("practice.counter", { current: 2, total: 3 }))).toBeVisible();
    expect(button(gr("lesson.next"))).toBeDisabled();
    await user.type(screen.getByRole("textbox", { name: gr("exercise.gap") }), "goes{Enter}");
    await waitFor(() => {
      expect(button(gr("lesson.next"))).toBeEnabled();
    });
    await user.click(button(gr("lesson.next")));

    expect(await screen.findByText(gr("practice.counter", { current: 3, total: 3 }))).toBeVisible();
    expect(button(gr("lesson.next"))).toBeDisabled();
    for (const piece of ["She", "goes", "to", "school"]) {
      await user.click(screen.getByRole("button", { name: piece, pressed: false }));
    }
    await user.click(button(gr("exercise.check")));
    await waitFor(() => {
      expect(button(gr("lesson.next"))).toBeEnabled();
    });
    await user.click(button(gr("lesson.next")));
    await stepName("use");
    expect(gateway.grammar.patches).toEqual([{ step: "use" }]);
  });

  test("f08_r01_a_closed_page_resumes_with_the_answers_already_given", async () => {
    const user = userEvent.setup();
    const gateway = atStep("practice");
    const first = open(PATH, gateway);
    await chooseAn(user);
    await screen.findByText("Because choose_answer 1");
    first.unmount();
    open(PATH, gateway);
    expect(await screen.findByText(gr("practice.counter", { current: 2, total: 3 }))).toBeVisible();
  });

  test("f08_r08_a_finished_session_on_an_answer_shows_a_notice", async () => {
    const user = userEvent.setup();
    const gateway = atStep("practice");
    open(PATH, gateway);
    await screen.findByRole("radio", { name: "an" });
    const held = gateway.grammar.sessions[0];
    if (held !== undefined) {
      held.finished = true;
    }
    await user.click(screen.getByRole("radio", { name: "an" }));
    await user.click(button(gr("exercise.check")));
    expect(await screen.findByText(gr("error.finished"))).toBeVisible();
    await stepName("wrap_up");
  });

  test("f08_r08_a_wrong_exercise_id_reloads_the_session", async () => {
    const user = userEvent.setup();
    const gateway = atStep("practice");
    open(PATH, gateway);
    await screen.findByRole("radio", { name: "an" });
    gateway.script(`POST /api/v1/grammar/sessions/${SESSION}/answers`, {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "exercise_id", code: "NOT_IN_SESSION" }],
    });
    await user.click(screen.getByRole("radio", { name: "an" }));
    await user.click(button(gr("exercise.check")));
    expect(await screen.findByText(gr("error.notInSession"))).toBeVisible();
    expect(gateway.count(`GET /api/v1/grammar/sessions/${SESSION}`)).toBe(1);
  });
});

async function writeSentence(user: ReturnType<typeof userEvent.setup>, text: string, at = 0) {
  const boxes = screen.getAllByRole("textbox", { name: gr("exercise.ownLabel") });
  await user.type(boxes[at] as HTMLElement, text);
  await user.click(
    screen.getAllByRole("button", { name: gr("exercise.checkOwn") })[at] as HTMLElement,
  );
}

function useGateway() {
  const gateway = atStep("use");
  gateway.grammar.ownSentences = [
    makeExercise(11, "own_sentence"),
    makeExercise(12, "own_sentence"),
  ];
  return gateway;
}

describe("use", () => {
  test("f08_r07_the_use_step_shows_ai_feedback_and_never_blocks", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const gateway = useGateway();
    gateway.grammar.needsCheck = true;
    open(PATH, gateway);
    expect(await screen.findByText("Write two sentences.")).toBeVisible();
    expect(button(gr("use.skip"))).toBeVisible();
    await writeSentence(user, "She go home");
    expect(await screen.findByText(gr("feedback.pending"))).toBeVisible();
    expect(gateway.grammar.answered[0]?.["value"]).toBe("She go home");

    await act(async () => {
      await vi.advanceTimersByTimeAsync(4100);
    });
    expect(await screen.findByText(gr("feedback.needsCheck"))).toBeVisible();
    const marks = document.querySelectorAll("mark");
    expect([...marks].map((mark) => mark.textContent)).toContain("go");
    expect(screen.getByText(gr("feedback.mayBeWrong"))).toBeVisible();
    expect(screen.getAllByText(gr("feedback.ai")).length).toBeGreaterThan(0);
    expect(screen.getByText("SVA-01")).toBeVisible();
    expect(document.body.textContent).not.toMatch(/band|score/i);

    await user.click(button(gr("use.skip")));
    await stepName("wrap_up");
    expect(gateway.grammar.patches[0]).toEqual({ step: "wrap_up" });
  });

  test("f08_r07_a_failed_comment_shows_a_message_and_the_step_can_be_left", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const gateway = useGateway();
    gateway.grammar.feedbackState = "failed";
    open(PATH, gateway);
    await screen.findByText("Write two sentences.");
    await writeSentence(user, "She go home");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4100);
    });
    expect(await screen.findByText(gr("feedback.failed"))).toBeVisible();
    await user.click(button(gr("use.skip")));
    await stepName("wrap_up");
  });

  test("f08_r07_polling_stops_after_a_minute_and_when_the_page_closes", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const gateway = useGateway();
    gateway.grammar.pollsToDone = 10_000;
    const view = open(PATH, gateway);
    await screen.findByText("Write two sentences.");
    await writeSentence(user, "She go home");
    await screen.findByText(gr("feedback.pending"));
    const reads = () => gateway.count(`GET /api/v1/grammar/sessions/${SESSION}`);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(61_000);
    });
    expect(await screen.findByText(gr("feedback.slow"))).toBeVisible();
    const atLimit = reads();
    expect(atLimit).toBeLessThanOrEqual(30);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(reads()).toBe(atLimit);
    await user.click(button(gr("feedback.retry")));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4100);
    });
    expect(reads()).toBeGreaterThan(atLimit);
    view.unmount();
    const afterClose = reads();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(reads()).toBe(afterClose);
  });

  test("f08_r07_a_hidden_tab_does_not_poll", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const gateway = useGateway();
    gateway.grammar.pollsToDone = 10_000;
    open(PATH, gateway);
    await screen.findByText("Write two sentences.");
    await writeSentence(user, "She go home");
    await screen.findByText(gr("feedback.pending"));
    act(() => {
      Object.defineProperty(document, "visibilityState", {
        configurable: true,
        get: () => "hidden",
      });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    const before = gateway.count(`GET /api/v1/grammar/sessions/${SESSION}`);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(gateway.count(`GET /api/v1/grammar/sessions/${SESSION}`)).toBe(before);
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => "visible",
    });
    document.dispatchEvent(new Event("visibilitychange"));
  });

  test("f08_r10_disagree_and_withdraw", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const gateway = useGateway();
    open(PATH, gateway);
    await screen.findByText("Write two sentences.");
    await writeSentence(user, "She go home");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4100);
    });
    await user.click(await screen.findByRole("button", { name: gr("feedback.disagree") }));
    expect(gateway.grammar.disputes).toHaveLength(1);
    await user.click(await screen.findByRole("button", { name: gr("feedback.withdraw") }));
    expect(gateway.grammar.withdrawals).toHaveLength(1);
    expect(await screen.findByRole("button", { name: gr("feedback.disagree") })).toBeVisible();

    gateway.script(`POST /api/v1/grammar/answers/${gateway.grammar.disputes[0] ?? ""}/dispute`, {
      status: 409,
      code: "NO_FEEDBACK",
    });
    await user.click(screen.getByRole("button", { name: gr("feedback.disagree") }));
    expect(await screen.findByText(gr("feedback.noFeedback"))).toBeVisible();
  });
});

describe("wrap-up", () => {
  test("f08_r01_wrap_up_shows_the_summary_without_a_band", async () => {
    const gateway = atStep("wrap_up");
    const answer = (n: number, correct: boolean) => ({
      answer_id: `0192e1b4-2a6d-7c80-8f44-6b7a9d10010${String(n)}`,
      exercise_id: `0192e1b4-2a6d-7c80-8f44-6b7a9d0e000${String(n)}`,
      value: "x",
      correct,
      accepted: ["x"],
      explanation: null,
      error_code: null,
      feedback: null,
      disputed: false,
    });
    gateway.grammar.startAnswers = [answer(1, true), answer(2, false)];
    open(PATH, gateway);
    expect(await screen.findByText(gr("wrap.answered", { count: 2 }))).toBeVisible();
    expect(screen.getByText(gr("wrap.correct", { count: 1 }))).toBeVisible();
    expect(screen.getByText(gr("mastery.not_started"))).toBeVisible();
    expect(screen.getAllByText(gr("mastery.learning")).length).toBeGreaterThan(0);
    expect(screen.getByText(gr("mastery.usableNote"))).toBeVisible();
    expect(screen.getByRole("link", { name: gr("wrap.back") })).toHaveAttribute(
      "href",
      "/grammar/today",
    );
    expect(await screen.findByRole("link", { name: gr("wrap.next") })).toHaveAttribute(
      "href",
      "/grammar/lesson/GR-2-05",
    );
    expect(document.body.textContent).not.toMatch(/band/i);
    expect(gateway.grammar.patches.filter((p) => p["finished"] === true)).toHaveLength(1);
  });

  test("f08_r01_wrap_up_reloads_when_the_session_is_already_finished", async () => {
    const gateway = atStep("wrap_up");
    gateway.script(PATCH, { status: 409, code: "SESSION_FINISHED" });
    gateway.grammar.finishOnRead = true;
    open(PATH, gateway);
    await stepName("wrap_up");
    await waitFor(() => {
      expect(gateway.count(`GET /api/v1/grammar/sessions/${SESSION}`)).toBe(1);
    });
    expect(await screen.findByText(gr("wrap.answered", { count: 0 }))).toBeVisible();
  });
});

describe("review", () => {
  test("f08_r01_review_shows_practice_then_the_wrap_up_with_a_rule_dialog", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    open(`/grammar/review/${CODE}`, gateway);
    expect(await screen.findByText(gr("practice.counter", { current: 1, total: 3 }))).toBeVisible();
    expect(screen.queryByRole("heading", { name: gr("step.examples") })).not.toBeInTheDocument();
    expect(gateway.grammar.started).toEqual([{ topic_code: CODE, mode: "review" }]);
    await user.click(button(gr("review.showRule")));
    expect(await screen.findByText("The rule text.")).toBeVisible();
  });

  test("f08_r01_a_failing_rule_dialog_is_an_error_with_a_retry_not_in_preparation", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    gateway.script(`GET /api/v1/grammar/topics/${CODE}/lesson`, {
      status: 500,
      code: "INTERNAL",
      traceId: "trace-rule",
    });
    open(`/grammar/review/${CODE}`, gateway);
    await screen.findByText(gr("practice.counter", { current: 1, total: 3 }));
    await user.click(button(gr("review.showRule")));
    expect(await screen.findByText(/trace-rule/)).toBeVisible();
    expect(screen.queryByText(gr("lesson.preparing"))).not.toBeInTheDocument();
    expect(screen.getByText(gr("practice.counter", { current: 1, total: 3 }))).toBeVisible();
    await user.click(screen.getByRole("button", { name: /try again/i }));
    expect(await screen.findByText("The rule text.")).toBeVisible();
  });

  test("f08_r01_a_missing_rule_in_the_dialog_is_in_preparation", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    gateway.script(`GET /api/v1/grammar/topics/${CODE}/lesson`, {
      status: 404,
      code: "NOT_FOUND",
    });
    open(`/grammar/review/${CODE}`, gateway);
    await screen.findByText(gr("practice.counter", { current: 1, total: 3 }));
    await user.click(button(gr("review.showRule")));
    expect(await screen.findByText(gr("lesson.preparing"))).toBeVisible();
    expect(screen.getByText(gr("practice.counter", { current: 1, total: 3 }))).toBeVisible();
  });
});
