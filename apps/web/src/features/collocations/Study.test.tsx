import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { makePhrase, makeSessionItem } from "../../test/fake-collocations";
import type { FakePhrase } from "../../test/fake-collocations";
import { col, en, open, signedIn } from "../../test/vocab-harness";
import type { FakeGateway } from "../../test/fake-gateway";

const STUDY = "/vocabulary/collocations/study";
const START = "POST /api/v1/collocations/sessions";
const ANSWERS = `${START}/0192e1b4-2a6d-7c80-8f44-6b7a9c4c0001/answers`;
const exam = { status: 409, code: "EXAM_IN_PROGRESS" };

type Step = Parameters<typeof makeSessionItem>[1];

function studying(step: Step, ...phrases: FakePhrase[]) {
  const gateway = signedIn();
  const all = phrases.length === 0 ? [makePhrase(1)] : phrases;
  gateway.collocations.phrases = all;
  gateway.collocations.session = all.map((phrase) => makeSessionItem(phrase, step));
  return gateway;
}

const answersTo = (gateway: FakeGateway) =>
  gateway.calls.filter((call) => `${call.method} ${call.path}` === ANSWERS);
const button = (name: string) => screen.findByRole("button", { name });
const recallBox = () => screen.findByRole("textbox", { name: col("study.recall") });

describe("steps", () => {
  test("f07_r23_the_steps_are_done_with_the_keyboard", async () => {
    const user = userEvent.setup();
    const gateway = studying("notice");
    const view = open(STUDY, gateway);
    const next = async () => {
      await waitFor(() => {
        expect(document.activeElement?.tagName).toBe("H2");
      });
      await user.tab();
      expect(screen.getByRole("button", { name: col("study.next") })).toHaveFocus();
      await user.keyboard("{Enter}");
    };

    const go = await button(col("study.continue"));
    expect(go).toHaveFocus();
    expect(screen.getByText(col("study.progress", { current: 1, total: 1 }))).toBeVisible();
    expect(view.container.querySelectorAll("mark")).toHaveLength(2);
    expect(await violationsIn(view.container)).toEqual([]);
    await user.keyboard("{Enter}");

    const wrong = await screen.findByRole("radio", { name: "do progress" });
    await waitFor(() => {
      expect(wrong).toHaveFocus();
    });
    await user.keyboard(" {ArrowDown}");
    expect(screen.getByRole("radio", { name: "make progress" })).toBeChecked();
    await user.keyboard("{Enter}");
    await screen.findByRole("heading", { name: col("study.right") });
    await next();

    const box = await recallBox();
    await waitFor(() => {
      expect(box).toHaveFocus();
    });
    await user.keyboard("make progress{Enter}");
    await screen.findByRole("heading", { name: col("study.right") });
    await next();

    const area = await screen.findByRole("textbox", { name: col("study.produce") });
    await waitFor(() => {
      expect(area).toHaveFocus();
    });
    await user.keyboard("I make progress every day.{Control>}{Enter}{/Control}");
    await screen.findByRole("heading", { name: col("study.right") });
    await next();

    expect(await screen.findByText(col("study.finished", { count: 1 }))).toBeVisible();
    const sent = answersTo(gateway);
    expect(gateway.collocations.answers.map((item) => item["step"])).toEqual([
      "notice",
      "contrast",
      "recall",
      "produce",
    ]);
    expect(gateway.collocations.answers[0]?.["value"]).toBe("");
    expect(gateway.collocations.answers[1]?.["value"]).toBe("make progress");
    expect(new Set(gateway.collocations.answers.map((item) => item["op_id"])).size).toBe(4);
    expect(new Set(sent.map((call) => call.key)).size).toBe(4);
  });

  test("f07_r23_the_next_visit_carries_on", async () => {
    const user = userEvent.setup();
    const gateway = studying("contrast");
    const view = open(STUDY, gateway);
    await user.click(await screen.findByRole("radio", { name: "make progress" }));
    await user.click(await button(col("study.check")));
    await screen.findByRole("heading", { name: col("study.right") });
    view.unmount();
    open(STUDY, gateway);
    expect(await recallBox()).toBeVisible();
    const keys = gateway.calls.filter((call) => call.path.endsWith("/sessions")).map((c) => c.key);
    expect(new Set(keys).size).toBe(2);
  });

  test("a contrast without choices is guessed and then shown", async () => {
    const user = userEvent.setup();
    const gateway = studying("contrast", makePhrase(1, { wrong_pairing: null }));
    open(STUDY, gateway);
    await user.click(await button(col("study.guess")));
    expect(await screen.findByRole("heading", { name: col("study.shown") })).toBeVisible();
    expect(screen.getByText(col("study.accepted", { forms: "make progress" }))).toBeVisible();
    expect(gateway.collocations.answers[0]?.["value"]).toBe("");
  });

  test("f07_r24_the_whole_phrase_is_not_shown_where_it_is_typed", async () => {
    const view = open(STUDY, studying("recall"));
    expect(await recallBox()).toBeVisible();
    expect(screen.getByText("We ____ good ____ today.")).toBeVisible();
    expect(view.container.innerHTML).not.toContain("make progress");
  });

  test("f07_r24_a_wrong_answer_is_told_and_can_be_retried", async () => {
    const user = userEvent.setup();
    open(STUDY, studying("recall"));
    await user.type(await recallBox(), "make progres{Enter}");
    expect(await screen.findByRole("heading", { name: col("study.wrong") })).toBeVisible();
    expect(screen.getByText(col("study.close"))).toBeVisible();
    expect(screen.getByText(col("study.accepted", { forms: "make progress" }))).toBeVisible();
    await user.click(screen.getByRole("button", { name: col("study.next") }));
    expect(await recallBox()).toHaveValue("");
  });

  test("f07_r24_a_wrong_answer_is_told_and_can_be_retried: a sentence keeps its text", async () => {
    const user = userEvent.setup();
    const gateway = studying("produce");
    open(STUDY, gateway);
    const area = await screen.findByRole("textbox", { name: col("study.produce") });
    await user.type(area, "I study a lot.");
    await user.click(await button(col("study.check")));
    expect(await screen.findByText(col("study.missing"))).toBeVisible();
    expect(area).toHaveValue("I study a lot.");
    await user.clear(area);
    await user.type(area, "I make progress.");
    await user.click(await button(col("study.check")));
    expect(await screen.findByRole("heading", { name: col("study.right") })).toBeVisible();
  });

  test("a skipped phrase comes back next time", async () => {
    const user = userEvent.setup();
    const gateway = studying(
      "recall",
      makePhrase(1),
      makePhrase(2, { phrase: "take part", meaning: { vi: null, en: "join in" } }),
    );
    open(STUDY, gateway);
    await user.click(await button(col("study.skip")));
    expect(await screen.findByText(col("study.progress", { current: 2, total: 2 }))).toBeVisible();
    await user.click(await button(col("study.skip")));
    expect(await screen.findByText(col("study.skipped", { count: 2 }))).toBeVisible();
    expect(gateway.collocations.answers).toEqual([]);
    await user.click(await button(col("study.more")));
    expect(await recallBox()).toBeVisible();
  });

  test("an empty session says there is nothing to study", async () => {
    open(STUDY);
    expect(await screen.findByText(col("study.none"))).toBeVisible();
  });
});

describe("faults", () => {
  test("f07_r23_a_failed_answer_is_sent_again_once", async () => {
    const user = userEvent.setup();
    const gateway = studying("recall");
    gateway.script(ANSWERS, { status: 503, code: "UNAVAILABLE" });
    open(STUDY, gateway);
    await user.type(await recallBox(), "make progress{Enter}");
    expect(await screen.findByText(col("study.failed"))).toBeVisible();
    expect(await recallBox()).toHaveValue("make progress");
    await user.click(await button(col("retry")));
    expect(await screen.findByRole("heading", { name: col("study.right") })).toBeVisible();
    const [first, second] = answersTo(gateway);
    expect(second?.key).toBe(first?.key);
    expect(second?.body).toEqual(first?.body);
    expect(gateway.collocations.answers).toHaveLength(1);
  });

  test("f07_r23_a_stale_step_restarts", async () => {
    const user = userEvent.setup();
    const gateway = studying("recall");
    gateway.script(ANSWERS, { status: 409, code: "WRONG_STEP" });
    open(STUDY, gateway);
    await user.type(await recallBox(), "make progress{Enter}");
    expect(await screen.findByText(col("study.wrongStep"))).toBeVisible();
    expect(await recallBox()).toHaveValue("");
    expect(gateway.count(START)).toBe(2);
  });

  test("f07_r23_a_stale_step_restarts: a phrase that is gone is passed over", async () => {
    const user = userEvent.setup();
    const gateway = studying(
      "recall",
      makePhrase(1),
      makePhrase(2, { phrase: "take part", meaning: { vi: null, en: "join in" } }),
    );
    gateway.script(ANSWERS, { status: 404, code: "NOT_FOUND" });
    open(STUDY, gateway);
    await user.type(await recallBox(), "make progress{Enter}");
    expect(await screen.findByText(col("study.gone"))).toBeVisible();
    expect(screen.getByText(col("study.progress", { current: 2, total: 2 }))).toBeVisible();
  });

  test("a refused value is named at the field", async () => {
    const user = userEvent.setup();
    const gateway = studying("recall");
    gateway.script(ANSWERS, {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "value", code: "INVALID" }],
    });
    open(STUDY, gateway);
    await user.type(await recallBox(), "x{Enter}");
    expect(await screen.findByText(col("study.invalid"))).toBeVisible();
  });

  test("f07_r20_an_exam_hides_every_phrase: study start and answer", async () => {
    const gateway = studying("notice");
    gateway.script(START, exam);
    const view = open(STUDY, gateway);
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(view.container.textContent).not.toContain("progress today");
    view.unmount();

    const user = userEvent.setup();
    const second = studying("notice");
    second.script(ANSWERS, exam);
    const again = open(STUDY, second);
    await user.click(await button(col("study.continue")));
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(again.container.textContent).not.toContain("make progress");
    expect(again.container.textContent).not.toContain("to improve");
  });
});
