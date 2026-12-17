import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import { i18n } from "../../i18n/setup";
import { violationsIn } from "../../test/a11y";
import { DEFAULT_ME, FakeGateway } from "../../test/fake-gateway";
import { ATTEMPT_ID, fillQuestions } from "../../test/fake-practice";
import { renderApp } from "../../test/render-app";
import { viText } from "../../test/vi";

const en = (key: string, namespace = "vocab", values: Record<string, string> = {}) =>
  i18n.getFixedT("en", namespace)(key, values);

function open(words: string[] | undefined) {
  const gateway = new FakeGateway({ signedIn: true });
  const record = gateway.practice.seed({
    id: ATTEMPT_ID,
    owner: DEFAULT_ME.id,
    state: "graded",
    questions: fillQuestions(8),
  });
  record.shapeResult = (base) => ({
    ...base,
    ...(words === undefined ? {} : { highlighted_words: words }),
    questions: base.questions.map((row) =>
      row.number === 1 ? { ...row, evidence: { text: "Art is old. The Curator opened it." } } : row,
    ),
  });
  const view = renderApp({ gateway, path: `/attempts/${ATTEMPT_ID}/result`, language: "en" });
  return { ...view, gateway };
}

const add = (word: string) =>
  screen.getByRole("button", { name: en("addWord", "result", { word }) });
const calls = (gateway: FakeGateway) =>
  gateway.calls.filter((call) => /dictionary|\/cards/.test(call.path));

describe("words highlighted in the exam", () => {
  test("f02_r08_highlighted_words_are_added_after_submit", async () => {
    const user = userEvent.setup();
    const { gateway, container } = open(["curator", "cur"]);
    await screen.findByRole("heading", { name: en("words", "result") });
    expect(calls(gateway)).toEqual([]);
    expect(await violationsIn(container)).toEqual([]);

    await user.click(add("curator"));
    let box = await screen.findByRole("dialog", { name: en("lookup.title") });
    await user.click(within(box).getByRole("button", { name: en("add.save") }));
    await within(box).findByText(en("add.saved"));
    await user.keyboard("{Escape}");

    await user.click(add("cur"));
    box = await screen.findByRole("dialog", { name: en("lookup.title") });
    await user.click(within(box).getByRole("button", { name: en("add.save") }));
    await within(box).findByText(en("add.saved"));
    expect(gateway.vocabulary.created).toEqual([
      {
        headword: "curator",
        context: {
          sentence: "The Curator opened it.",
          source_kind: "listening",
          attempt_id: ATTEMPT_ID,
        },
      },
      { headword: "cur" },
    ]);
    expect(viText("addWord", "result", { word: "x" })).not.toBe(
      en("addWord", "result", { word: "x" }),
    );
  });

  test("there is no section without highlighted words", async () => {
    open(undefined);
    await screen.findByRole("heading", { name: "Part 1" });
    expect(screen.queryByRole("heading", { name: en("words", "result") })).toBeNull();
  });
});
