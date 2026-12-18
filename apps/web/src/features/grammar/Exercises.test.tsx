import { readFileSync } from "node:fs";
import { join } from "node:path";

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import { makeExercise } from "../../test/fake-grammar";
import { setViewport } from "../../test/viewport";
import { CODE, gr, lessonGateway, open } from "./harness";

const PATH = `/grammar/lesson/${CODE}`;
const KINDS = [
  "choose_answer",
  "fill_blank",
  "verb_form",
  "fix_error",
  "reorder",
  "combine",
  "rewrite",
] as const;

function allKinds() {
  const gateway = lessonGateway();
  gateway.grammar.startStep = "practice";
  gateway.grammar.specs = KINDS.map((kind, index) => makeExercise(index + 1, kind));
  return gateway;
}

const button = (name: string) => screen.getByRole("button", { name });
const next = () => button(gr("lesson.next"));

describe("kinds", () => {
  test("f08_r08_each_kind_can_be_done_with_the_keyboard", async () => {
    const user = userEvent.setup();
    const gateway = allKinds();
    open(PATH, gateway);
    await screen.findByText(gr("practice.counter", { current: 1, total: 7 }));

    await user.tab();
    while (!document.activeElement?.matches("input[type=radio]")) {
      await user.tab();
    }
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("radio", { name: "an" })).toBeChecked();
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(next()).toHaveFocus();
    });
    expect(screen.getByText(gr("exercise.correct")).closest("[aria-live=polite]")).not.toBeNull();
    await user.keyboard("{Enter}");

    const typed: [string, string][] = [
      ["textbox", "goes"],
      ["textbox", "goes"],
    ];
    for (const [, text] of typed) {
      const field = await screen.findByRole("textbox");
      field.focus();
      await user.keyboard(`${text}{Enter}`);
      await waitFor(() => {
        expect(next()).toHaveFocus();
      });
      await user.keyboard("{Enter}");
    }

    const fix = await screen.findByRole("textbox", { name: gr("exercise.fixLabel") });
    expect(fix).toHaveValue("She go to school.");
    fix.focus();
    await user.keyboard("{Control>}a{/Control}She goes to school.{Enter}");
    await waitFor(() => {
      expect(next()).toHaveFocus();
    });
    await user.keyboard("{Enter}");

    await screen.findByText(gr("practice.counter", { current: 5, total: 7 }));
    await user.keyboard("3412{Enter}");
    await waitFor(() => {
      expect(next()).toHaveFocus();
    });
    await user.keyboard("{Enter}");

    const joined: [string, string][] = [
      [gr("exercise.combineLabel"), "It was raining so we stayed at home."],
      [gr("exercise.rewriteLabel"), "She is so tall."],
    ];
    for (const [label, text] of joined) {
      const field = await screen.findByRole("textbox", { name: label });
      field.focus();
      await user.keyboard(`${text}{Enter}`);
      await waitFor(() => {
        expect(next()).toHaveFocus();
      });
      if (label !== gr("exercise.rewriteLabel")) {
        await user.keyboard("{Enter}");
      }
    }

    const sent = gateway.grammar.answered.map((item) => item["value"]);
    expect(sent).toEqual([
      "an",
      "goes",
      "goes",
      "She goes to school.",
      ["She", "goes", "to", "school"],
      "It was raining so we stayed at home.",
      "She is so tall.",
    ]);
  });

  test("f08_r08_reorder_works_without_dragging_and_keeps_server_order", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    gateway.grammar.startStep = "practice";
    gateway.grammar.specs = [
      makeExercise(1, "reorder", { pieces: ["the", "cat", "the", "mat", "on", "sat"] }),
    ];
    open(PATH, gateway);
    const pool = async () =>
      (await screen.findAllByRole("button", { pressed: false })).map((item) => item.textContent);
    expect(await pool()).toEqual(["the", "cat", "the", "mat", "on", "sat"]);

    const pieces = screen.getAllByRole("button", { pressed: false });
    await user.click(pieces[0] as HTMLElement);
    await user.click(pieces[1] as HTMLElement);
    const line = screen.getByLabelText(gr("exercise.answerLine"));
    expect(
      within(line)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["the", "cat"]);
    expect(await pool()).toEqual(["the", "cat", "the", "mat", "on", "sat"].filter((_, i) => i > 1));

    await user.click(within(line).getAllByRole("button")[0] as HTMLElement);
    expect(
      within(line)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["cat"]);
    await user.click(button(gr("exercise.clear")));
    expect(within(line).queryAllByRole("button")).toHaveLength(0);

    await user.click(screen.getAllByRole("button", { name: "the" })[1] as HTMLElement);
    await user.click(screen.getAllByRole("button", { name: "cat" })[0] as HTMLElement);
    await user.keyboard("{Backspace}");
    expect(within(line).getAllByRole("button")).toHaveLength(1);
    expect(within(line).getByRole("button").textContent).toBe("the");
    await user.click(screen.getAllByRole("button", { name: "the" })[0] as HTMLElement);
    expect(
      within(line)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["the", "the"]);
    await user.click(button(gr("exercise.check")));
    await waitFor(() => {
      expect(gateway.grammar.answered[0]?.["value"]).toEqual(["the", "the"]);
    });
  });

  test("f08_r08_removing_a_piece_by_keyboard_keeps_the_focus_on_a_piece", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    gateway.grammar.startStep = "practice";
    gateway.grammar.specs = [makeExercise(1, "reorder", { pieces: ["the", "cat", "sat"] })];
    open(PATH, gateway);
    const pool = await screen.findAllByRole("button", { pressed: false });
    await user.click(pool[0] as HTMLElement);
    await user.click(pool[1] as HTMLElement);
    const line = screen.getByRole("group", { name: gr("exercise.answerLine") });
    const [first, second] = within(line).getAllByRole("button");
    (first as HTMLElement).focus();
    await user.keyboard("{Enter}");
    expect(within(line).getAllByRole("button")).toHaveLength(1);
    expect(document.activeElement).not.toBe(document.body);
    expect(document.activeElement).toHaveClass("grammar-piece");
    expect(second).toBeDefined();
    const remaining = within(line).getByRole("button");
    remaining.focus();
    await user.keyboard("{Enter}");
    expect(within(line).queryAllByRole("button")).toHaveLength(0);
    expect(document.activeElement).not.toBe(document.body);
    expect(document.activeElement).toHaveClass("grammar-piece");
  });

  test("f08_r08_shortcuts_are_off_when_the_setting_is_off_or_a_field_has_focus", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    gateway.grammar.startStep = "practice";
    gateway.grammar.specs = [makeExercise(1, "choose_answer"), makeExercise(2, "fill_blank")];
    const first = open(PATH, gateway);
    await screen.findByRole("radio", { name: "an" });
    await user.keyboard("3");
    expect(screen.getByRole("radio", { name: "the" })).toBeChecked();
    first.unmount();

    localStorage.setItem("learn-ielts.prefs.v1", JSON.stringify({ shortcuts: false }));
    gateway.grammar.sessions.length = 0;
    open(PATH, gateway);
    await screen.findByRole("radio", { name: "an" });
    await user.keyboard("2");
    expect(screen.getByRole("radio", { name: "an" })).not.toBeChecked();
  });

  test("f08_r08_a_number_typed_in_a_field_is_not_a_shortcut", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    gateway.grammar.startStep = "practice";
    gateway.grammar.specs = [makeExercise(1, "fill_blank"), makeExercise(2, "reorder")];
    open(PATH, gateway);
    const field = await screen.findByRole("textbox", { name: gr("exercise.gap") });
    await user.type(field, "12");
    expect(field).toHaveValue("12");
  });

  test("f08_r08_the_text_fields_keep_the_phone_keyboard_and_a_limit", async () => {
    const gateway = allKinds();
    gateway.grammar.specs = [makeExercise(1, "fill_blank"), makeExercise(2, "combine")];
    open(PATH, gateway);
    const field = await screen.findByRole("textbox", { name: gr("exercise.gap") });
    expect(field).toHaveAttribute("maxlength", "1000");
    expect(field).toHaveAttribute("autocomplete", "off");
    expect(field).toHaveAttribute("spellcheck", "false");
    expect(field).toHaveAttribute("autocapitalize", "off");
    expect(field).toHaveAttribute("inputmode", "text");
  });

  test("f08_r08_a_phone_can_do_it", async () => {
    setViewport(360);
    const css = readFileSync(join(__dirname, "grammar.css"), "utf8");
    for (const rule of [".grammar-piece", ".grammar-option", ".grammar-gap"]) {
      expect(css).toMatch(new RegExp(`\\${rule} \\{[^}]*min-height: var\\(--tap-target\\);`));
    }
    expect(css).toMatch(/\.grammar-stack \{[^}]*min-width: 0;/);
    expect(css).toMatch(/\.grammar-card \{[^}]*min-width: 0;/);
    expect(css).toMatch(/overflow-wrap: anywhere/);
    const gateway = allKinds();
    open(PATH, gateway);
    await screen.findByText(gr("practice.counter", { current: 1, total: 7 }));
    const container = document.querySelector("main") as HTMLElement;
    expect(container.scrollWidth).toBeLessThanOrEqual(container.clientWidth);
    expect(next()).toBeVisible();
    expect(screen.getByRole("radio", { name: "an" }).closest("label")).toHaveClass(
      "grammar-option",
    );
  });
});

describe("report", () => {
  test("f08_r08_report_a_wrong_exercise", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    gateway.grammar.startStep = "practice";
    open(PATH, gateway);
    await user.click(await screen.findByRole("button", { name: gr("report.open") }));
    await user.click(screen.getByRole("radio", { name: gr("report.reasons.typo") }));
    await user.type(screen.getByRole("textbox", { name: gr("report.note") }), "a typo here");
    await user.click(screen.getByRole("button", { name: gr("report.send") }));
    await waitFor(() => {
      expect(gateway.grammar.reports).toEqual([
        {
          exercise: gateway.grammar.specs[0]?.exercise.exercise_id,
          body: { reason: "typo", note: "a typo here" },
        },
      ]);
    });
    expect(await screen.findByText(gr("report.sent"))).toBeVisible();
  });

  test("f08_r08_a_report_for_a_missing_exercise_shows_a_message", async () => {
    const user = userEvent.setup();
    const gateway = lessonGateway();
    gateway.grammar.startStep = "practice";
    open(PATH, gateway);
    await user.click(await screen.findByRole("button", { name: gr("report.open") }));
    gateway.script(
      `POST /api/v1/grammar/exercises/${gateway.grammar.specs[0]?.exercise.exercise_id ?? ""}/report`,
      { status: 404, code: "NOT_FOUND" },
    );
    await user.click(screen.getByRole("button", { name: gr("report.send") }));
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(screen.queryByText(gr("report.sent"))).not.toBeInTheDocument();
  });
});
