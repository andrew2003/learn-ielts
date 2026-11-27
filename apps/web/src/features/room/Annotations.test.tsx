import { fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, test } from "vitest";

import "../../test/idb";
import {
  ATTEMPT_ID,
  USER,
  fillQuestions,
  openRoom,
  setVisibility,
  until,
} from "../../test/room-harness";
import type { FakeQuestion } from "../../test/fake-practice";
import { mixedTest, questionId } from "../../test/fake-practice";
import { readAnnotations, writeItems } from "./annotations/store";
import type { Item } from "./annotations/model";

beforeEach(() => {
  localStorage.clear();
  window.getSelection()?.removeAllRanges();
});

function withPrompts(prompts: Record<number, string>): FakeQuestion[] {
  return fillQuestions().map((q) => ({ ...q, prompt: prompts[q.number] ?? q.prompt }));
}

const promptOf = (n: number): Element => {
  const found = document.querySelector(`[data-prompt][data-question="${questionId(n)}"]`);
  if (found === null) {
    throw new Error(`No prompt for question ${String(n)}`);
  }
  return found;
};

/** Selects `needle` inside one text node of the element, the way a drag would. */
function select(root: Element, needle: string, to?: string): void {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let first: { node: Text; at: number } | null = null;
  let last: { node: Text; at: number } | null = null;
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const text = node as Text;
    const at = text.data.indexOf(needle);
    if (at >= 0 && first === null) {
      first = { node: text, at };
      if (to === undefined) {
        last = { node: text, at: at + needle.length };
      }
    }
    const end = to === undefined ? -1 : text.data.indexOf(to);
    if (to !== undefined && end >= 0) {
      last = { node: text, at: end + to.length };
    }
  }
  if (first === null || last === null) {
    throw new Error(`Cannot select ${needle}`);
  }
  const range = document.createRange();
  range.setStart(first.node, first.at);
  range.setEnd(last.node, last.at);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
}

const highlightButton = () => screen.getByRole("button", { name: "Highlight" });
const open = async (options: Parameters<typeof openRoom>[0] = {}) => {
  const rig = openRoom({ state: "listening", remainingMs: 1_800_000, ...options });
  await screen.findByRole("heading", { name: "Part 1" });
  return rig;
};
const reopen = async (rig: ReturnType<typeof openRoom>) => {
  const again = openRoom({ gateway: rig.gateway, state: "listening" });
  await screen.findByRole("heading", { name: "Part 1" });
  return again;
};
const puts = (rig: ReturnType<typeof openRoom>) => rig.gateway.practice.attempt().annotationPuts;
const highlightsOnServer = (rig: ReturnType<typeof openRoom>) =>
  rig.gateway.practice.attempt().annotations.items.filter((item) => item.kind === "highlight");

describe("annotations of the room", () => {
  test("f02_r05_highlight_survives_reload", async () => {
    const rig = await open({
      questions: withPrompts({ 1: "The curator opened the ______ early" }),
    });
    select(promptOf(1), "curator");
    fireEvent.click(highlightButton());
    expect(document.querySelector("mark")).toHaveTextContent("curator");
    await until(() => puts(rig).length === 1);
    expect(puts(rig)[0]?.items).toMatchObject([
      { kind: "highlight", question_id: questionId(1), start: 4, end: 11 },
    ]);
    rig.unmount();
    await reopen(rig);
    await waitFor(() => {
      expect(document.querySelector("mark")).toHaveTextContent("curator");
    });
    expect(highlightsOnServer(rig)).toHaveLength(1);
  });

  test("f02_r05_highlight_offsets_are_code_points", async () => {
    const prompt = "\u{1F600} café then curator ______ end";
    const rig = await open({ questions: withPrompts({ 1: prompt }) });
    select(promptOf(1), "curator");
    fireEvent.click(highlightButton());
    await until(() => puts(rig).length === 1);
    const start = Array.from(prompt.slice(0, prompt.indexOf("curator"))).length;
    expect(start).not.toBe(prompt.indexOf("curator"));
    expect(puts(rig)[0]?.items).toMatchObject([{ kind: "highlight", start, end: start + 7 }]);
    expect(document.querySelector("mark")).toHaveTextContent("curator");
    expect(document.querySelectorAll("mark")).toHaveLength(1);
  });

  test("f02_r05_highlight_survives_reload_offline", async () => {
    const rig = await open({
      questions: withPrompts({ 1: "The curator opened the ______ early" }),
    });
    rig.gateway.offline = true;
    select(promptOf(1), "curator");
    fireEvent.click(highlightButton());
    await waitFor(async () => {
      expect((await readAnnotations(USER, ATTEMPT_ID))?.items).toHaveLength(1);
    });
    rig.unmount();
    rig.gateway.offline = false;
    await reopen(rig);
    await waitFor(() => {
      expect(document.querySelector("mark")).toHaveTextContent("curator");
    });
    await until(() => puts(rig).length === 1);
    expect(puts(rig)).toHaveLength(1);
    expect(puts(rig)[0]?.items).toMatchObject([{ kind: "highlight", start: 4, end: 11 }]);
  });

  test("f02_r05_highlight_without_selection_marks_the_prompt_by_keyboard", async () => {
    const user = userEvent.setup();
    await open({ questions: withPrompts({ 1: "Name of the ______ hall" }) });
    for (let i = 0; i < 30 && document.activeElement !== highlightButton(); i += 1) {
      await user.tab();
    }
    expect(highlightButton()).toHaveFocus();
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.querySelectorAll("mark")).toHaveLength(2);
    });
    expect([...document.querySelectorAll("mark")].map((m) => m.textContent)).toEqual([
      "Name of the ",
      " hall",
    ]);
    await user.click(screen.getByRole("button", { name: "Clear highlights" }));
    await waitFor(() => {
      expect(document.querySelectorAll("mark")).toHaveLength(0);
    });
  });

  test("f02_r05_highlight_never_crosses_the_blank", async () => {
    const rig = await open({ questions: withPrompts({ 1: "a ______ b" }) });
    select(promptOf(1), "a", "b");
    fireEvent.click(highlightButton());
    await until(() => puts(rig).length === 1);
    expect(puts(rig)[0]?.items).toMatchObject([
      { kind: "highlight", start: 0, end: 2 },
      { kind: "highlight", start: 8, end: 10 },
    ]);
  });

  test("f02_r05_overlapping_highlights_merge", async () => {
    await open({ questions: withPrompts({ 1: "alpha beta gamma delta ______" }) });
    select(promptOf(1), "alpha beta");
    fireEvent.click(highlightButton());
    let stored: Item[] = [];
    await waitFor(async () => {
      stored = (await readAnnotations(USER, ATTEMPT_ID))?.items ?? [];
      expect(stored).toHaveLength(1);
    });
    const firstId = stored[0]?.id;
    select(promptOf(1), "beta", "gamma");
    fireEvent.click(highlightButton());
    await waitFor(async () => {
      const now = (await readAnnotations(USER, ATTEMPT_ID))?.items ?? [];
      expect(now).toMatchObject([{ id: firstId, start: 0, end: 16 }]);
    });
  });

  test("f02_r05_prompt_text_is_never_html", async () => {
    const rig = await open({ questions: withPrompts({ 1: "<b>x</b> ______ <i>y</i>" }) });
    expect(screen.getByText("<b>x</b>", { exact: false })).toBeInTheDocument();
    expect(promptOf(1).querySelector("b, i")).toBeNull();
    rig.unmount();
    rig.gateway.practice.serverAnnotations([
      {
        id: "0192f9a0-7c3e-7b52-9a10-3d5e8f4a0001",
        kind: "note",
        question_id: questionId(1),
        text: "<img src=x onerror=alert(1)>",
      },
    ]);
    await reopen(rig);
    const note = await screen.findByLabelText("Note for question 1");
    expect(note).toHaveValue("<img src=x onerror=alert(1)>");
    expect(document.querySelector("img")).toBeNull();
  });

  test("f02_r05_mark_for_review_shows_in_the_bar_and_survives_reload", async () => {
    const user = userEvent.setup();
    const rig = await open();
    await user.click(screen.getByRole("textbox", { name: /^Question 5\b/ }));
    const mark = screen.getByRole("button", { name: "Mark for review" });
    expect(mark).toHaveAttribute("aria-pressed", "false");
    await user.click(mark);
    const flagged = await screen.findByRole("button", { name: "Question 5, marked for review" });
    expect(flagged.querySelector(".room-bar__flag")).not.toBeNull();
    expect(mark).toHaveAttribute("aria-pressed", "true");
    await until(() => puts(rig).length === 1);
    rig.unmount();
    await reopen(rig);
    expect(
      await screen.findByRole("button", { name: "Question 5, marked for review" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("textbox", { name: /^Question 5\b/ }));
    await user.click(screen.getByRole("button", { name: "Mark for review" }));
    await screen.findByRole("button", { name: "Question 5" });
  });

  test("f02_r05_mark_for_review_marks_both_numbers_of_a_choose_two_block", async () => {
    const user = userEvent.setup();
    const { questions, groups } = mixedTest();
    await open({ questions, groups });
    await user.click(screen.getAllByRole("checkbox")[0] as HTMLElement);
    await user.click(screen.getByRole("button", { name: "Mark for review" }));
    expect(
      await screen.findByRole("button", { name: /^Question 5, .*marked for review$/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Question 6, marked for review" }),
    ).toBeInTheDocument();
  });

  test("f02_r05_note_is_saved_and_empty_note_deletes_it", async () => {
    const user = userEvent.setup();
    await open();
    await user.click(screen.getByRole("button", { name: "Note" }));
    const box = screen.getByLabelText("Note for question 1");
    expect(box).toHaveFocus();
    expect(box).toHaveAttribute("maxLength", "2000");
    await user.type(box, "ask about the date");
    await waitFor(async () => {
      expect((await readAnnotations(USER, ATTEMPT_ID))?.items).toMatchObject([
        { kind: "note", question_id: questionId(1), text: "ask about the date" },
      ]);
    });
    await user.clear(box);
    await user.tab();
    await waitFor(async () => {
      expect((await readAnnotations(USER, ATTEMPT_ID))?.items).toEqual([]);
    });
  });

  test("f02_r05_annotations_sync_retries_and_takes_412", async () => {
    const rig = await open({
      questions: withPrompts({ 1: "The curator opened the ______ early" }),
    });
    const path = `PUT /api/v1/attempts/${ATTEMPT_ID}/annotations`;
    rig.gateway.script(
      path,
      { status: 503, code: "UNAVAILABLE" },
      { status: 503, code: "UNAVAILABLE" },
    );
    rig.gateway.practice.outdateAnnotationsOnce();
    select(promptOf(1), "curator");
    fireEvent.click(highlightButton());
    await until(() => puts(rig).length === 1, 15_000);
    expect(puts(rig)).toHaveLength(1);
    expect(puts(rig)[0]?.version).toBe(1);
    expect(puts(rig)[0]?.items).toMatchObject([{ kind: "highlight", start: 4, end: 11 }]);
    expect(highlightsOnServer(rig)).toHaveLength(1);
    expect(rig.gateway.count(path)).toBe(4);
    const keys = rig.gateway.calls
      .filter((c) => `${c.method} ${c.path}` === path)
      .map((c) => c.key);
    expect(new Set(keys).size).toBe(4);
  }, 25_000);

  test("f02_r05_dirty_local_list_beats_the_server_on_load_but_clean_one_does_not", async () => {
    const rig = await open({
      questions: withPrompts({ 1: "The curator opened the ______ early" }),
    });
    rig.unmount();
    const local: Item[] = [
      {
        id: "0192f9a0-7c3e-7b52-9a10-3d5e8f4a0002",
        kind: "highlight",
        question_id: questionId(1),
        start: 4,
        end: 11,
      },
    ];
    const remote: Item[] = [
      {
        id: "0192f9a0-7c3e-7b52-9a10-3d5e8f4a0003",
        kind: "highlight",
        question_id: questionId(1),
        start: 12,
        end: 18,
      },
    ];
    await writeItems(USER, ATTEMPT_ID, local);
    rig.gateway.practice.serverAnnotations(remote);
    rig.gateway.practice.serverAnnotations(remote);
    const second = await reopen(rig);
    await until(() => puts(rig).length === 1);
    expect(puts(rig)[0]?.items).toEqual(local);
    expect(puts(rig)[0]?.version).toBe(2);
    expect(document.querySelector("mark")).toHaveTextContent("curator");

    // A clean device list gives way to a newer server list.
    await waitFor(async () => {
      expect((await readAnnotations(USER, ATTEMPT_ID))?.dirty).toBe(false);
    });
    second.unmount();
    rig.gateway.practice.serverAnnotations(remote);
    const before = puts(rig).length;
    await reopen(rig);
    await waitFor(() => {
      expect(document.querySelector("mark")).toHaveTextContent("opened");
    });
    expect(puts(rig)).toHaveLength(before);
  });

  test("f02_r05_tools_are_disabled_when_read_only", async () => {
    const rig = await open({
      questions: withPrompts({ 1: "The curator opened the ______ early" }),
    });
    rig.unmount();
    rig.gateway.practice.serverAnnotations([
      {
        id: "0192f9a0-7c3e-7b52-9a10-3d5e8f4a0004",
        kind: "highlight",
        question_id: questionId(1),
        start: 4,
        end: 11,
      },
      {
        id: "0192f9a0-7c3e-7b52-9a10-3d5e8f4a0005",
        kind: "note",
        question_id: questionId(1),
        text: "kept",
      },
    ]);
    await reopen(rig);
    await waitFor(() => {
      expect(document.querySelector("mark")).toHaveTextContent("curator");
    });
    rig.gateway.practice.claimElsewhere();
    fireEvent.change(screen.getByRole("textbox", { name: /^Question 1\b/ }), {
      target: { value: "typed" },
    });
    setVisibility("hidden");
    await screen.findByRole("heading", { name: /Another tab or device took over/ });
    for (const name of ["Highlight", "Clear highlights", "Mark for review", "Note"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
    expect(screen.getByLabelText("Note for question 1")).toBeDisabled();
    expect(document.querySelector("mark")).toHaveTextContent("curator");
    await new Promise((resolve) => setTimeout(resolve, 1200));
    expect(puts(rig)).toHaveLength(0);
  });
});
