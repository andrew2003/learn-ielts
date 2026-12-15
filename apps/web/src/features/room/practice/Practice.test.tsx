import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, test } from "vitest";

import "../../../test/idb";
import {
  ATTEMPT_ID,
  fillQuestions,
  openRoom,
  until,
  contextHolder,
} from "../../../test/room-harness";
import type { RoomOptions } from "../../../test/room-harness";
import { PREFERENCES_KEY } from "../../../app/preferences";
import { TOOLS_KEY } from "./tools-store";

beforeEach(() => {
  localStorage.clear();
});

const onePart = (count: number) => fillQuestions(count).map((q) => ({ ...q, part: 1 }));
const input = (n: number) =>
  screen.getByRole("textbox", { name: new RegExp(`^Question ${String(n)}\\b`) });
const REVEAL = `POST /api/v1/attempts/${ATTEMPT_ID}/reveal`;
const GROUPS = [
  {
    position: 1,
    part: 1,
    type: "note_completion",
    first_question: 1,
    last_question: 4,
    instruction: "Complete the notes.",
  },
];

async function open(options: RoomOptions = {}) {
  const rig = openRoom({
    questions: onePart(8),
    practice: {},
    ...options,
  });
  await screen.findByRole("heading", { name: "Part 1" });
  return rig;
}

describe("the Practice room", () => {
  test("f02_r01_practice_room_opens_for_a_practicing_attempt", async () => {
    await open();
    expect(screen.getByRole("toolbar", { name: "Listening tools" })).toBeInTheDocument();
    expect(screen.queryByText("Time left")).toBeNull();
    expect(screen.queryByText(/sound check/i)).toBeNull();
    expect(input(1)).toBeInTheDocument();
  });

  test("f02_r01_hidden_bar_looks_like_the_exam", async () => {
    const mainOf = () =>
      (document.getElementById("room-main")?.outerHTML ?? "").replace(/_r_[0-9a-z]+_/g, "_r_");
    const ready = async () => {
      await screen.findByRole("heading", { name: "Part 1" });
      await waitFor(() => {
        expect(screen.queryByText(/Audio is still loading/)).toBeNull();
        expect(screen.getByRole("button", { name: "Continue" })).not.toHaveAttribute(
          "aria-disabled",
        );
      });
    };
    openRoom({ questions: onePart(8), state: "listening", remainingMs: 600_000 });
    await ready();
    const exam = mainOf();
    cleanup();
    localStorage.setItem(TOOLS_KEY, JSON.stringify({ hidden: true }));
    openRoom({ questions: onePart(8), practice: { reveal: "at_end" } });
    await ready();
    expect(screen.queryByRole("toolbar", { name: "Listening tools" })).toBeNull();
    expect(mainOf()).toBe(exam);
  });

  test("f02_r01_hidden_bar_starts_the_audio_from_the_continue_panel", async () => {
    const user = userEvent.setup();
    localStorage.setItem(TOOLS_KEY, JSON.stringify({ hidden: true }));
    await open();
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Continue" })).not.toHaveAttribute("aria-disabled");
    });
    expect(contextHolder.current?.scheduled ?? []).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => {
      expect(contextHolder.current?.scheduled.length).toBeGreaterThan(0);
    });
    expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
    await user.keyboard(" ");
    expect(screen.queryByRole("toolbar", { name: "Listening tools" })).toBeNull();
  });

  test("f02_r01_hiding_the_bar_moves_the_focus_to_the_view_menu", async () => {
    const user = userEvent.setup();
    await open();
    await user.click(
      screen
        .getByRole("toolbar", { name: "Listening tools" })
        .querySelector("button:last-of-type") as HTMLElement,
    );
    expect(screen.queryByRole("toolbar", { name: "Listening tools" })).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Display" }));
  });

  test("f02_r02_the_bar_says_why_it_cannot_play", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ questions: onePart(8), practice: {}, slowParts: [2] });
    await screen.findByRole("heading", { name: "Part 1" });
    expect(await screen.findByText(/Audio is still loading: Part 2/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Play" })).toBeDisabled();
    rig.unmount();
    cleanup();
    const { preloadEnv } = await import("../audio/preload");
    const { partBytes } = await import("../../../test/room-harness");
    const failing = openRoom({ questions: onePart(8), practice: {} });
    const real = preloadEnv.fetch;
    let wrong = true;
    preloadEnv.fetch = (url) =>
      wrong && url.includes("0002") ? Promise.resolve(new Response(partBytes(9))) : real(url);
    await screen.findByRole("heading", { name: "Part 1" });
    expect(await screen.findByText("The audio of this part is damaged.")).toBeInTheDocument();
    wrong = false;
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => {
      expect(screen.queryByText("The audio of this part is damaged.")).toBeNull();
      expect(screen.getByRole("button", { name: "Play" })).toBeEnabled();
    });
    failing.unmount();
  });

  test("f02_r01_hidden_choice_survives_a_reload", async () => {
    localStorage.setItem(TOOLS_KEY, JSON.stringify({ hidden: true }));
    await open();
    expect(screen.queryByRole("toolbar", { name: "Listening tools" })).toBeNull();
    localStorage.removeItem(TOOLS_KEY);
  });

  test("f02_r01_exam_never_gets_the_bar", async () => {
    const rig = openRoom({ questions: onePart(4), state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    expect(screen.queryByRole("toolbar", { name: "Listening tools" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Hide tools" })).toBeNull();
    expect(rig.gateway.practice.attempt().practice).toBeNull();
  });

  test("f02_r02_bar_shortcuts_follow_the_preference_and_the_focus", async () => {
    const user = userEvent.setup();
    await open();
    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: "Speed" })).toBeEnabled();
    });
    const key = (name: string, target: Element = document.body, init = {}) =>
      fireEvent.keyDown(target, { key: name, ...init });
    key("]");
    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: "Speed" })).toHaveValue("1.25");
    });
    key("[");
    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: "Speed" })).toHaveValue("1");
    });
    key(" ");
    expect(await screen.findByRole("button", { name: "Pause" })).toBeInTheDocument();
    expect(contextHolder.current?.scheduled.length).toBeGreaterThan(0);
    key(" ");
    expect(await screen.findByRole("button", { name: "Play" })).toBeInTheDocument();
    key("ArrowRight");
    await waitFor(() => {
      key("a");
      expect(screen.getByText(/Loop: A 00:03 to B –/)).toBeInTheDocument();
    });
    key("ArrowRight");
    await waitFor(() => {
      key("b");
      expect(screen.getByText("Loop: A 00:03 to B 00:06")).toBeInTheDocument();
    });
    key("ArrowLeft");
    await user.click(screen.getByRole("button", { name: "Clear loop" }));
    key("b");
    await waitFor(() => {
      expect(screen.getByText(/Loop: A – to B 00:03/)).toBeInTheDocument();
    });
    await user.click(screen.getByRole("button", { name: "Clear loop" }));

    await user.click(input(1));
    key("]", input(1));
    key("a", input(1));
    key(" ", input(1));
    key("]", document.body, { ctrlKey: true });
    expect(screen.getByRole("combobox", { name: "Speed" })).toHaveValue("1");
    expect(screen.getByText("Loop: A – to B –")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Play" })).toBeInTheDocument();
  });

  test("f02_r02_shortcuts_leave_buttons_and_the_question_navigator_alone", async () => {
    await open();
    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: "Speed" })).toBeEnabled();
    });
    const back = screen.getByRole("button", { name: "Back 3 s" });
    const number = within(screen.getByRole("group", { name: "Questions" })).getByRole("button", {
      name: /5/,
    });
    for (const target of [back, number]) {
      for (const name of [" ", "ArrowRight", "ArrowLeft", "a", "b", "]"]) {
        fireEvent.keyDown(target, { key: name });
      }
    }
    const prevented = new KeyboardEvent("keydown", {
      key: "]",
      bubbles: true,
      cancelable: true,
    });
    prevented.preventDefault();
    document.body.dispatchEvent(prevented);
    expect(screen.getByRole("combobox", { name: "Speed" })).toHaveValue("1");
    expect(screen.getByText("Loop: A – to B –")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Play" })).toBeInTheDocument();
  });

  test("f02_r02_hidden_bar_ignores_the_shortcuts", async () => {
    const user = userEvent.setup();
    await open();
    await user.click(screen.getByRole("button", { name: "Hide tools" }));
    for (const name of [" ", "ArrowRight", "a", "b", "]"]) {
      fireEvent.keyDown(document.body, { key: name });
    }
    await user.click(screen.getByRole("button", { name: "Display" }));
    await user.click(screen.getByRole("button", { name: "Show tools" }));
    expect(screen.getByRole("combobox", { name: "Speed" })).toHaveValue("1");
    expect(screen.getByText("Loop: A – to B –")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Play" })).toBeInTheDocument();
  });

  test("f02_r02_shortcuts_are_off_when_the_preference_says_so", async () => {
    localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ shortcuts: false }));
    await open();
    fireEvent.keyDown(document.body, { key: "]" });
    expect(screen.getByRole("combobox", { name: "Speed" })).toHaveValue("1");
    localStorage.removeItem(PREFERENCES_KEY);
  });

  test("f02_r02_loop_buttons_set_and_clear_the_loop", async () => {
    const user = userEvent.setup();
    await open();
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Set A" })).toBeEnabled();
    });
    await user.click(screen.getByRole("button", { name: "Set A" }));
    expect(screen.getByText(/Loop: A 00:00 to B –/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear loop" }));
    expect(screen.getByText("Loop: A – to B –")).toBeInTheDocument();
  });

  test("f02_r02_soft_timer_never_closes", async () => {
    const user = userEvent.setup();
    const rig = await open({ practice: { timerMs: 1500 }, remainingMs: 1500 });
    expect(screen.getByText("Practice timer")).toBeInTheDocument();
    await until(() => document.body.textContent.includes("Time is up, you can go on"), 3500);
    expect(screen.getByText("Time is up, you can go on")).toBeInTheDocument();
    fireEvent.change(input(1), { target: { value: "late" } });
    await user.click(screen.getByRole("button", { name: "Submit" }));
    const dialog = await screen.findByRole("dialog");
    expect(rig.gateway.practice.attempt().submitted).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Submit" }));
    await until(() => rig.router.state.location.pathname.endsWith("/result"));
    expect(rig.gateway.practice.attempt().submitted?.reason).toBe("user");
  });
});

describe("reveal", () => {
  test("f02_r02_reveal_by_policy_after_question", async () => {
    const user = userEvent.setup();
    const rig = await open({ practice: { reveal: "after_question" } });
    expect(screen.queryByRole("button", { name: "Check this group" })).toBeNull();
    fireEvent.change(input(1), { target: { value: "right" } });
    await waitFor(() => {
      expect(screen.getAllByRole("button", { name: "Check" }).length).toBe(8);
    });
    await user.click(screen.getAllByRole("button", { name: "Check" })[0] as HTMLElement);
    expect(await screen.findByText("Question 1: right")).toBeInTheDocument();
    const sent = rig.gateway.calls.filter((c) => `${c.method} ${c.path}` === REVEAL);
    expect(sent).toHaveLength(1);
    expect(sent[0]?.body).toMatchObject({ scope: { type: "question", number: 1 } });
    expect(sent[0]?.key).not.toBeNull();
    expect(input(1)).toHaveAttribute("readonly");
    expect(document.body.textContent).not.toContain("answer 1");
  });

  test("f02_r02_reveal_by_policy_after_group_and_at_end", async () => {
    const user = userEvent.setup();
    const rig = await open({ practice: { reveal: "after_group" }, groups: GROUPS });
    fireEvent.change(input(2), { target: { value: "x" } });
    await user.click(await screen.findByRole("button", { name: "Check this group" }));
    expect(await screen.findByText("Question 2: wrong")).toBeInTheDocument();
    expect(await screen.findByText("Question 1: no answer yet")).toBeInTheDocument();
    expect(rig.gateway.calls.some((c) => `${c.method} ${c.path}` === REVEAL)).toBe(true);
    expect(screen.queryByRole("button", { name: "Check" })).toBeNull();
  });

  test("f02_r02_reveal_at_end_has_no_buttons", async () => {
    await open({ practice: { reveal: "at_end" }, groups: GROUPS });
    expect(screen.queryByRole("button", { name: /^Check/ })).toBeNull();
  });

  test("f02_r02_reveal_retry_reuses_its_key_and_offline_is_fixable", async () => {
    const user = userEvent.setup();
    const rig = await open({ practice: { reveal: "after_question" } });
    fireEvent.change(input(1), { target: { value: "a" } });
    rig.gateway.script(REVEAL, { status: 503, code: "UNAVAILABLE" });
    const button = async () =>
      (await screen.findAllByRole("button", { name: "Check" }))[0] as HTMLElement;
    await user.click(await button());
    expect(await screen.findByText(/server is busy/)).toBeInTheDocument();
    await user.click(await button());
    expect(await screen.findByText("Question 1: right")).toBeInTheDocument();
    const keys = rig.gateway.calls
      .filter((c) => `${c.method} ${c.path}` === REVEAL)
      .map((c) => c.key);
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBe(keys[1]);
    expect(input(1)).toHaveValue("a");
  });

  test("f02_r02_a_revealed_rejection_restores_the_stored_value_and_the_mark", async () => {
    const rig = await open({ practice: { reveal: "after_question" } });
    const record = rig.gateway.practice.attempt();
    const first = record.questions[0];
    rig.gateway.practice.serverSet(first?.id ?? "", "stored", 1);
    record.practice?.revealed.push({
      question_id: first?.id ?? "",
      number: 1,
      answered: true,
      correct: true,
    });
    fireEvent.change(input(1), { target: { value: "typed" } });
    expect(await screen.findByText("Question 1: right")).toBeInTheDocument();
    await waitFor(() => {
      expect(input(1)).toHaveValue("stored");
    });
    expect(input(1)).toHaveAttribute("readonly");
  });
});
