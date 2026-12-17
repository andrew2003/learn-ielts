import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test } from "vitest";

import "../../test/idb";
import { i18n } from "../../i18n/setup";
import { violationsIn } from "../../test/a11y";
import { questionId } from "../../test/fake-practice";
import type { FakeQuestion } from "../../test/fake-practice";
import { EXAMPLE_LOOKUP } from "../../test/fake-vocabulary";
import { fillQuestions, openRoom } from "../../test/room-harness";
import type { RoomOptions } from "../../test/room-harness";
import { viText } from "../../test/vi";
import { lookupEnv } from "./lookup/word-at";
import { TOOLS_KEY } from "./practice/tools-store";

const en = (key: string, namespace = "vocab") => i18n.getFixedT("en", namespace)(key);
const saved = { ...lookupEnv };

beforeEach(() => {
  localStorage.clear();
  window.getSelection()?.removeAllRanges();
});
afterEach(() => {
  Object.assign(lookupEnv, saved);
});

const PROMPT = "Old news. The curator opened the ______ gallery. It was busy.";
const questions: FakeQuestion[] = fillQuestions(8).map((q) =>
  q.number === 1 ? { ...q, prompt: PROMPT } : q,
);

async function room(options: RoomOptions = { practice: {} }) {
  const rig = openRoom({ questions, ...options });
  rig.gateway.vocabulary.lookups.set("curator", EXAMPLE_LOOKUP);
  await screen.findByRole("heading", { name: "Part 1" });
  return rig;
}

function textNode(word: string): { node: Text; at: number } {
  const root = document.querySelector(`[data-prompt][data-question="${questionId(1)}"]`);
  const walker = document.createTreeWalker(root as Element, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const at = (node as Text).data.indexOf(word);
    if (at >= 0) {
      return { node: node as Text, at };
    }
  }
  throw new Error(`No ${word}`);
}

/** A click in the middle of a word, the way the browser would report it. */
function clickWord(word: string): void {
  const { node, at } = textNode(word);
  lookupEnv.caretAt = () => ({ node, offset: at + 2 });
  fireEvent.click(node.parentElement as Element);
}

function select(word: string): void {
  const { node, at } = textNode(word);
  const range = document.createRange();
  range.setStart(node, at);
  range.setEnd(node, at + word.length);
  window.getSelection()?.removeAllRanges();
  window.getSelection()?.addRange(range);
}

const lookupButton = () => screen.queryByRole("button", { name: en("tools.lookup", "room") });
const dialog = () => screen.findByRole("dialog", { name: en("lookup.title") });
const wordCalls = (rig: Awaited<ReturnType<typeof room>>) =>
  rig.gateway.calls.filter((call) => /dictionary|\/cards/.test(call.path));

describe("looking a word up while practising", () => {
  test("f02_r08_a_word_is_looked_up_and_saved_in_practice", async () => {
    const user = userEvent.setup();
    const rig = await room();
    clickWord("curator");
    const box = await dialog();
    expect(within(box).getByRole("textbox", { name: en("add.word") })).toHaveValue("curator");
    await user.click(await within(box).findByRole("radio", { name: /museum/ }));
    await user.click(within(box).getByRole("button", { name: en("add.save") }));
    expect(await within(box).findByText(en("add.saved"))).toBeVisible();
    expect(rig.gateway.vocabulary.created).toEqual([
      {
        headword: "curator",
        sense_id: EXAMPLE_LOOKUP.entries[0]?.senses[0]?.sense_id,
        context: {
          sentence: "The curator opened the ____ gallery.",
          source_kind: "listening",
          section_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e03",
        },
      },
    ]);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  test("a selection is looked up with the button, also from the keyboard", async () => {
    const user = userEvent.setup();
    const rig = await room();
    select("curator opened");
    const button = lookupButton() as HTMLElement;
    fireEvent.click(button);
    let box = await dialog();
    expect(within(box).getByRole("textbox", { name: en("add.word") })).toHaveValue(
      "curator opened",
    );
    expect(within(box).getByRole("textbox", { name: en("add.sentence") })).toHaveValue(
      "The curator opened the ____ gallery.",
    );
    await user.keyboard("{Escape}");

    window.getSelection()?.removeAllRanges();
    button.focus();
    await user.keyboard("{Enter}");
    box = await dialog();
    const word = within(box).getByRole("textbox", { name: en("add.word") });
    expect(word).toHaveValue("");
    expect(wordCalls(rig)).toHaveLength(1);
    await user.type(word, "curator{Enter}");
    expect(await within(box).findByRole("radio", { name: /museum/ })).toBeVisible();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(button).toHaveFocus();
    });
  });

  test("a click on a control or with a selection opens nothing", async () => {
    const user = userEvent.setup();
    const rig = await room({
      practice: {},
      questions: questions.map((q) =>
        q.number === 1
          ? { ...q, question_type: "multiple_choice", options: [{ letter: "A", text: "curator" }] }
          : q,
      ),
    });
    await user.click(screen.getByRole("radio", { name: /curator/ }));
    expect(screen.getByRole("radio", { name: /curator/ })).toBeChecked();
    select("opened");
    clickWord("curator");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(wordCalls(rig)).toEqual([]);
  });

  test("f02_r08_lookup_locks_while_an_exam_is_open", async () => {
    const rig = await room();
    rig.gateway.script("GET /api/v1/dictionary/lookup", {
      status: 409,
      code: "EXAM_IN_PROGRESS",
    });
    clickWord("curator");
    const box = await dialog();
    expect(await within(box).findByText(en("lock.title"))).toBeVisible();
    expect(within(box).queryByRole("radio")).toBeNull();
  });

  test("hidden practice tools hide the lookup as in the exam", async () => {
    localStorage.setItem(TOOLS_KEY, JSON.stringify({ hidden: true }));
    const rig = await room();
    expect(lookupButton()).toBeNull();
    clickWord("curator");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(wordCalls(rig)).toEqual([]);
  });

  test("f07_r15_new_screens_are_accessible_in_both_languages", async () => {
    await room();
    clickWord("curator");
    const box = await dialog();
    await within(box).findByRole("radio", { name: /museum/ });
    expect(await violationsIn(box)).toEqual([]);
    for (const key of ["lookup.title", "lookup.description"]) {
      expect(viText(key, "vocab")).not.toBe(en(key));
    }
  });
});

describe("the exam", () => {
  test.each(["sound_check", "listening", "review_2min", "interrupted", "lost"] as const)(
    "f03_r20_exam_has_no_way_to_a_meaning: %s",
    async (state) => {
      const rig = openRoom({
        questions,
        state: state === "lost" ? "listening" : state,
        remainingMs: 600_000,
      });
      await screen.findByRole("main");
      if (state === "lost") {
        await screen.findByRole("heading", { name: "Part 1" });
        rig.gateway.practice.claimElsewhere();
        const first = screen.getAllByRole("textbox")[0] as HTMLElement;
        fireEvent.change(first, { target: { value: "x" } });
        fireEvent.blur(first);
        await screen.findByRole("heading", { name: en("lost.title", "room") }, { timeout: 8000 });
      }
      if (state !== "sound_check") {
        await screen.findByRole("heading", { name: "Part 1" });
        act(() => {
          select("curator");
        });
        clickWord("curator");
        window.getSelection()?.removeAllRanges();
        clickWord("curator");
      }
      expect(lookupButton()).toBeNull();
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(wordCalls(rig)).toEqual([]);
    },
  );
});
