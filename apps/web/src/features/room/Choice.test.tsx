import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import "../../test/idb";
import { choiceOptions, fillQuestions, mixedTest, questionId } from "../../test/fake-practice";
import type { FakeGroup, FakeQuestion } from "../../test/fake-practice";
import { violationsIn } from "../../test/a11y";
import { openRoom, until } from "../../test/room-harness";
import { setViewport } from "../../test/viewport";

async function open(
  questions: FakeQuestion[] = mixedTest().questions,
  groups: FakeGroup[] | null = mixedTest().groups,
  state: "listening" | "review_2min" = "listening",
) {
  const rig = openRoom({
    state,
    remainingMs: 900_000,
    questions,
    ...(groups === null ? {} : { groups }),
  });
  await screen.findByRole("heading", { name: "Part 1" });
  // The first read of the device store may not land on top of a first click.
  await new Promise((resolve) => setTimeout(resolve, 150));
  return rig;
}

const stored = (rig: Awaited<ReturnType<typeof open>>, n: number) =>
  rig.gateway.practice.valueOf(questionId(n));
const writes = (rig: Awaited<ReturnType<typeof open>>) => rig.gateway.practice.attempt().stored;

describe("choice questions", () => {
  test("f02_r12_choice_picks_one_letter_by_mouse_and_keyboard", async () => {
    const user = userEvent.setup();
    const rig = await open();
    const group = screen.getByRole("group", { name: /Question 4/ });
    const radios = within(group).getAllByRole("radio");
    expect(radios).toHaveLength(3);
    await user.click(within(group).getByRole("radio", { name: /A Choice A/ }));
    await user.keyboard("{ArrowDown}");
    expect(within(group).getByRole("radio", { name: /B Choice B/ })).toBeChecked();
    await until(() => stored(rig, 4) === "B");
    expect(stored(rig, 4)).toBe("B");
    const before = writes(rig).length;
    expect(before).toBeGreaterThan(0);
    // The group takes one Tab stop (the checked radio), then the Clear button.
    within(group)
      .getByRole("radio", { name: /B Choice B/ })
      .focus();
    await user.tab();
    expect(document.activeElement).toBe(
      within(group).getByRole("button", { name: "Clear answer" }),
    );
  });

  test("f02_r12_clear_answer_stores_null", async () => {
    const user = userEvent.setup();
    const rig = await open();
    const group = screen.getByRole("group", { name: /Question 4/ });
    await user.click(within(group).getByRole("radio", { name: /C Choice C/ }));
    expect(screen.getByRole("button", { name: "Question 4, answered" })).toBeInTheDocument();
    await user.click(within(group).getByRole("button", { name: "Clear answer" }));
    await until(() => stored(rig, 4) === null);
    expect(stored(rig, 4)).toBeNull();
    expect(screen.getByRole("button", { name: "Question 4" })).toBeInTheDocument();
    expect(within(group).getByRole("radio", { name: /C Choice C/ })).not.toBeChecked();
  });

  test("f02_r12_third_pick_of_choose_two_is_blocked_and_reminded", async () => {
    const user = userEvent.setup();
    const rig = await open();
    const block = screen.getByRole("group", { name: /Questions 5 to 6: choose 2 answers/ });
    const box = (letter: string) =>
      within(block).getByRole("checkbox", { name: new RegExp(`^${letter} Choice`) });
    await user.click(box("A"));
    await user.click(box("C"));
    await until(() => stored(rig, 5) !== undefined && stored(rig, 6) !== undefined);
    const count = writes(rig).length;
    await user.click(box("E"));
    expect(box("E")).not.toBeChecked();
    expect(within(block).getByRole("status")).toHaveTextContent(
      "You can choose only 2 answers. Clear one first.",
    );
    box("E").focus();
    await user.keyboard(" ");
    expect(box("E")).not.toBeChecked();
    expect(box("E")).toBeEnabled();
    await new Promise((resolve) => setTimeout(resolve, 800));
    expect(writes(rig)).toHaveLength(count);
    await user.click(box("A"));
    expect(within(block).getByRole("status")).toHaveTextContent("");
    await user.click(box("E"));
    await until(() => stored(rig, 5) !== undefined);
    await waitFor(() => {
      expect(stored(rig, 5)).toEqual(["C"]);
      expect(stored(rig, 6)).toEqual(["E"]);
    });
  });

  test("f02_r12_choose_two_marks_both_numbers_answered", async () => {
    const user = userEvent.setup();
    await open();
    const block = screen.getByRole("group", { name: /Questions 5 to 6/ });
    const bar = screen.getByRole("group", { name: "Questions" });
    await user.click(within(block).getByRole("checkbox", { name: /^B Choice/ }));
    expect(within(bar).getByRole("button", { name: "Question 5, answered" })).toBeInTheDocument();
    expect(within(bar).getByRole("button", { name: "Question 6" })).toBeInTheDocument();
    await user.click(within(block).getByRole("checkbox", { name: /^D Choice/ }));
    expect(within(bar).getByRole("button", { name: "Question 6, answered" })).toBeInTheDocument();
    await user.click(within(bar).getByRole("button", { name: "Question 6, answered" }));
    await waitFor(() => {
      expect(document.activeElement).toBe(
        within(block).getByRole("checkbox", { name: /^A Choice/ }),
      );
    });
  });

  test("f02_r12_choose_two_survives_reload", async () => {
    const user = userEvent.setup();
    const rig = await open();
    const block = screen.getByRole("group", { name: /Questions 5 to 6/ });
    await user.click(within(block).getByRole("checkbox", { name: /^E Choice/ }));
    await user.click(within(block).getByRole("checkbox", { name: /^B Choice/ }));
    await until(() => stored(rig, 6) !== undefined);
    rig.unmount();
    openRoom({ gateway: rig.gateway, state: "listening", remainingMs: 900_000 });
    const again = await screen.findByRole("group", { name: /Questions 5 to 6/ });
    await waitFor(() => {
      expect(within(again).getByRole("checkbox", { name: /^B Choice/ })).toBeChecked();
      expect(within(again).getByRole("checkbox", { name: /^E Choice/ })).toBeChecked();
    });
    expect(within(again).getByRole("checkbox", { name: /^A Choice/ })).not.toBeChecked();
  });

  test("f02_r12_matching_select_by_keyboard", async () => {
    const user = userEvent.setup();
    const rig = await open();
    const select = screen.getByRole("combobox", { name: /Question 8/ });
    expect(select).toHaveAccessibleName(/^Question 8 Prompt 8/);
    screen.getByRole("combobox", { name: /Question 7/ }).focus();
    await user.tab();
    expect(document.activeElement).toBe(select);
    await user.selectOptions(select, "C");
    await until(() => stored(rig, 8) === "C");
    expect(stored(rig, 8)).toBe("C");
    expect(select).toHaveValue("C");
    const legend = document.querySelector('[data-group="4"] .room-legend');
    expect(legend?.textContent).toContain("AChoice A");
    expect(legend?.textContent).toContain("EChoice E");
    await user.selectOptions(select, "");
    await until(() => stored(rig, 8) === null);
    expect(stored(rig, 8)).toBeNull();
  });

  test("f02_r12_map_group_shows_letters_and_picture_notice", async () => {
    await open();
    const select = screen.getByRole("combobox", { name: /Question 10/ });
    expect(within(select).getAllByRole("option")).toHaveLength(5);
    expect(screen.getByText("The picture is not shown in this version")).toBeVisible();
    expect(document.querySelector("img")).toBeNull();
    expect(screen.getByText("Shared list text")).toBeInTheDocument();
  });

  test("f02_r12_choice_without_options_shows_missing_notice", async () => {
    const { questions, groups } = mixedTest();
    const broken = questions.map((q) => {
      const copy = { ...q };
      if (q.number === 4) {
        delete copy.options;
      }
      return copy;
    });
    await open(broken, groups);
    expect(screen.getByText("The choices for question 4 are missing")).toBeVisible();
    expect(screen.queryByRole("group", { name: /Question 4/ })).toBeNull();
    expect(screen.getByRole("textbox", { name: /^Question 1\b/ })).toBeInTheDocument();
  });

  test("f02_r12_group_instruction_replaces_generic_line", async () => {
    await open();
    expect(screen.getAllByText("Complete the form.")).toHaveLength(1);
    expect(screen.getAllByText("Questions 5 to 6")).toHaveLength(1);
    expect(screen.getAllByText("Choose TWO letters.")).toHaveLength(1);
    expect(screen.queryByText("Questions 1 to 10: complete the form.")).toBeNull();
  });

  test("f02_r12_old_attempt_without_group_data_keeps_the_generic_lines", async () => {
    await open(fillQuestions().slice(0, 3), null);
    expect(screen.getByText("Questions 1 to 1: complete the form.")).toBeVisible();
  });

  test("f02_r12_content_text_is_never_html", async () => {
    const { questions, groups } = mixedTest();
    const evil = "<img src=x onerror=alert(1)>";
    const changed = questions.map((q) =>
      q.number === 4
        ? { ...q, options: [{ letter: "A", text: evil }, ...choiceOptions(2).slice(1)] }
        : q,
    );
    await open(
      changed,
      groups.map((g) => (g.position === 2 ? { ...g, instruction: evil } : g)),
    );
    expect(screen.getAllByText(evil, { exact: false }).length).toBeGreaterThan(0);
    expect(document.querySelector("img")).toBeNull();
  });

  test("f02_r12_tab_order_of_a_mixed_part", async () => {
    const user = userEvent.setup();
    const { container } = await open();
    const first = screen.getByRole("textbox", { name: /^Question 1\b/ });
    first.focus();
    const order: string[] = [];
    for (let i = 0; i < 12; i += 1) {
      const active = document.activeElement as HTMLElement;
      order.push(active.getAttribute("role") ?? active.tagName.toLowerCase());
      expect(active).toHaveAccessibleName();
      await user.tab();
    }
    expect(order.slice(0, 3)).toEqual(["input", "input", "input"]);
    const domOrder = [
      ...container.querySelectorAll<HTMLElement>(
        ".room-part__questions input, .room-part__questions select, .room-part__questions button",
      ),
    ];
    expect(domOrder.indexOf(screen.getByRole("radio", { name: /A Choice A/ }))).toBeGreaterThan(
      domOrder.indexOf(screen.getByRole("textbox", { name: /^Question 3\b/ })),
    );
    expect(await violationsIn(container)).toEqual([]);
  });

  test("f02_r10_read_only_choice_controls_keep_their_value", async () => {
    const user = userEvent.setup();
    const rig = await open();
    const group = screen.getByRole("group", { name: /Question 4/ });
    await user.click(within(group).getByRole("radio", { name: /B Choice/ }));
    const block = screen.getByRole("group", { name: /Questions 5 to 6/ });
    await user.click(within(block).getByRole("checkbox", { name: /^A Choice/ }));
    await user.selectOptions(screen.getByRole("combobox", { name: /Question 7/ }), "B");
    await until(() => stored(rig, 7) === "B");
    rig.gateway.practice.claimElsewhere();
    rig.gateway.practice.setState("listening");
    window.dispatchEvent(new Event("online"));
    await screen.findByText("Another tab or device took over this exam.", {}, { timeout: 15_000 });
    expect(screen.getByRole("radio", { name: /B Choice/ })).toBeDisabled();
    expect(screen.getByRole("radio", { name: /B Choice/ })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: /^A Choice/ })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: /^A Choice/ })).toBeDisabled();
    expect(screen.getByRole("combobox", { name: /Question 7/ })).toBeDisabled();
    expect(screen.getByRole("combobox", { name: /Question 7/ })).toHaveValue("B");
  });
});

describe("phone layout", () => {
  test("f02_r05_phone_has_two_tabs_and_no_horizontal_overflow", async () => {
    setViewport(360);
    const user = userEvent.setup();
    const rig = await open();
    const tabs = screen.getAllByRole("tab");
    expect(tabs.map((tab) => tab.textContent)).toEqual(["Questions", "Instructions"]);
    expect(tabs[0]).toHaveAttribute("aria-selected", "true");
    await user.click(screen.getByRole("radio", { name: /A Choice A/ }));
    await until(() => rig.gateway.practice.valueOf(questionId(4)) === "A");
    expect(rig.gateway.practice.valueOf(questionId(4))).toBe("A");
    tabs[0]?.focus();
    await user.keyboard("{ArrowRight}");
    expect(tabs[1]).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("Shared list text")).toBeVisible();
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(360);
    expect(await violationsIn(document.body)).toEqual([]);
    rig.unmount();
    setViewport(900);
    await open();
    expect(screen.queryAllByRole("tab")).toHaveLength(0);
    expect(screen.getByText("Shared list text")).toBeVisible();
    expect(await violationsIn(document.body)).toEqual([]);
  });

  test("f02_r05_phone_bar_number_shows_the_questions_before_it_focuses", async () => {
    setViewport(360);
    const user = userEvent.setup();
    await open();
    await user.click(screen.getByRole("tab", { name: "Instructions" }));
    expect(screen.getByRole("tab", { name: "Instructions" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    const hiddenAtFocus: boolean[] = [];
    const onFocusIn = (event: Event) => {
      const target = event.target as HTMLElement;
      if (target.matches("input[type='radio']")) {
        hiddenAtFocus.push(target.closest("[role='tabpanel']")?.hasAttribute("hidden") ?? false);
      }
    };
    document.addEventListener("focusin", onFocusIn);
    try {
      const bar = screen.getByRole("group", { name: "Questions" });
      await user.click(within(bar).getByRole("button", { name: "Question 4" }));
      await until(() => hiddenAtFocus.length > 0);
    } finally {
      document.removeEventListener("focusin", onFocusIn);
    }
    expect(screen.getByRole("tab", { name: "Questions" })).toHaveAttribute("aria-selected", "true");
    expect(hiddenAtFocus.at(-1)).toBe(false);
    expect(document.activeElement?.closest("[role='tabpanel']")).not.toHaveAttribute("hidden");
    expect(document.activeElement?.matches("input[type='radio']")).toBe(true);
  });

  test("f02_r05_phone_reminder_shows_once_in_the_sound_check", async () => {
    setViewport(360);
    const rig = openRoom({ state: "sound_check" });
    expect(await screen.findByText("A bigger screen is easier for the exam")).toBeVisible();
    expect(screen.getAllByText("A bigger screen is easier for the exam")).toHaveLength(1);
    rig.unmount();
    setViewport(1200);
    openRoom({ state: "sound_check" });
    await screen.findByText("Sound check");
    expect(screen.queryByText("A bigger screen is easier for the exam")).toBeNull();
  });
});
