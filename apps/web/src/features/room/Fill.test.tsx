import { fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import "../../test/idb";
import { fillQuestions, questionId } from "../../test/fake-practice";
import { ATTEMPT_ID, USER, openRoom, setVisibility, until } from "../../test/room-harness";
import { readAnswers } from "./store/answers";

const input = (n: number) =>
  screen.getByRole("textbox", { name: new RegExp(`^Question ${String(n)}\\b`) });

async function open(questions = fillQuestions()) {
  const rig = openRoom({ state: "listening", remainingMs: 900_000, questions });
  await screen.findByRole("heading", { name: "Part 1" });
  return rig;
}

describe("fill-in questions", () => {
  test("f02_r12_ten_inputs_tab_in_order_with_readable_names", async () => {
    const user = userEvent.setup();
    await open();
    input(1).focus();
    for (let n = 1; n <= 10; n += 1) {
      const field = input(n);
      expect(document.activeElement).toBe(field);
      expect(field).toHaveAccessibleName(new RegExp(`^Question ${String(n)} Item ${String(n)} is`));
      expect(field).toHaveAccessibleDescription(/Write no more than 2 words and\/or 1 number/);
      expect(field).toHaveAttribute("autocomplete", "off");
      expect(field).toHaveAttribute("spellcheck", "false");
      expect(field).toHaveAttribute("maxlength", "200");
      expect(field.tabIndex).toBe(0);
      if (n < 10) {
        await user.tab();
      }
    }
    expect(screen.getAllByRole("textbox")).toHaveLength(10);
  });

  test("f02_r12_prompt_without_a_blank_still_has_an_input_and_enter_goes_next", async () => {
    const user = userEvent.setup();
    const questions = fillQuestions().map((q) =>
      q.number === 1
        ? { ...q, prompt: "Name of the cafe" }
        : q.number === 2
          ? { ...q, prompt: "Meet at ____ near the ____ gate" }
          : q,
    );
    const rig = await open(questions);
    expect(screen.getAllByRole("textbox")).toHaveLength(10);
    expect(input(1)).toHaveAccessibleName(/^Question 1 Name of the cafe/);
    expect(input(2)).toHaveAccessibleName(/^Question 2 Meet at/);
    await user.click(input(1));
    await user.keyboard("{Enter}");
    expect(document.activeElement).toBe(input(2));
    await user.click(input(10));
    await user.keyboard("{Enter}");
    await screen.findByRole("heading", { name: "Part 2" });
    await waitFor(() => {
      expect(document.activeElement).toBe(input(11));
    });
    expect(rig.gateway.calls.some((c) => c.path.endsWith("/submit"))).toBe(false);
  });

  test("f02_r12_word_limit_warns_but_never_blocks", async () => {
    const user = userEvent.setup();
    const rig = await open();
    await user.type(input(1), "one two three");
    const warning = await screen.findByText(
      "This is more than the word limit, so it may be marked wrong.",
    );
    expect(input(1)).toHaveAccessibleDescription(/more than the word limit/);
    expect(warning).toBeVisible();
    expect(input(1)).toHaveValue("one two three");
    setVisibility("hidden");
    await until(() => rig.gateway.practice.valueOf(questionId(1)) === "one two three");
    expect(rig.gateway.practice.valueOf(questionId(1))).toBe("one two three");
  });

  test("f02_r12_composition_is_not_saved_midway", async () => {
    await open();
    const field = input(1);
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "n" } });
    fireEvent.change(field, { target: { value: "ni" } });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(await readAnswers(USER, ATTEMPT_ID)).toEqual({});
    expect(field).toHaveValue("ni");
    fireEvent.change(field, { target: { value: "nihao" } });
    fireEvent.compositionEnd(field);
    await waitFor(async () => {
      expect(await readAnswers(USER, ATTEMPT_ID)).toEqual({ [questionId(1)]: "nihao" });
    });
  });

  test("f02_r12_unsupported_type_shows_a_notice_and_no_input", async () => {
    const user = userEvent.setup();
    const questions = fillQuestions().map((q) =>
      q.number === 3 ? { ...q, question_type: "flow_chart_completion" } : q,
    );
    await open(questions);
    expect(screen.getByText("Question 3: this question type is not available yet.")).toBeVisible();
    expect(screen.queryByRole("textbox", { name: /^Question 3\b/ })).toBeNull();
    expect(screen.getAllByRole("textbox")).toHaveLength(9);
    await user.type(input(4), "works");
    expect(input(4)).toHaveValue("works");
    expect(screen.getByRole("button", { name: "Question 3" })).toBeInTheDocument();
  });

  test("f02_r12_empty_answer_is_sent_as_null", async () => {
    const user = userEvent.setup();
    const rig = await open();
    await user.type(input(1), "abc");
    setVisibility("hidden");
    await until(() => rig.gateway.practice.valueOf(questionId(1)) === "abc");
    await user.clear(input(1));
    setVisibility("hidden");
    await until(() => rig.gateway.practice.valueOf(questionId(1)) === null);
    expect(rig.gateway.practice.valueOf(questionId(1))).toBeNull();
    expect(rig.gateway.practice.attempt().stored.at(-1)?.value).toBeNull();
  });
});

describe("question bar", () => {
  test("numbers and parts move focus and show what is answered", async () => {
    const user = userEvent.setup();
    await open();
    expect(screen.getByRole("button", { name: "Question 12" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Question 12" }));
    await screen.findByRole("heading", { name: "Part 2" });
    await waitFor(() => {
      expect(document.activeElement).toBe(input(12));
    });
    await user.type(input(12), "x");
    expect(screen.getByRole("button", { name: "Question 12, answered" })).toHaveAttribute(
      "aria-current",
      "true",
    );
    screen.getByRole("button", { name: "Question 12, answered" }).focus();
    await user.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Question 13" }));
    await user.click(screen.getByRole("button", { name: "Part 1" }));
    await screen.findByRole("heading", { name: "Part 1" });
  });
});
