import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { makePhrase, phraseId } from "../../test/fake-collocations";
import type { FakePhrase } from "../../test/fake-collocations";
import { col, en, open, signedIn } from "../../test/vocab-harness";

const practice = (kind: string) => `/vocabulary/collocations/practice/${kind}`;
const exam = { status: 409, code: "EXAM_IN_PROGRESS" };
const learned = (n: number, overrides: Partial<FakePhrase> = {}) =>
  makePhrase(n, { step: "done", variants: ["make headway"], ...overrides });

function withPhrases(...phrases: FakePhrase[]) {
  const gateway = signedIn();
  gateway.collocations.phrases = phrases;
  return gateway;
}

const box = (name: string) => screen.findByRole("textbox", { name });
const check = () => screen.getByRole("button", { name: col("practice.check") });
const result = (name: "right" | "wrong") =>
  screen.findByRole("heading", { name: col(`practice.${name}`) });

describe("f07_r27_each_exercise_rates_into_the_schedule", () => {
  test("hunt reads the phrase out of its sentence", async () => {
    const user = userEvent.setup();
    const gateway = withPhrases(learned(1));
    const view = open(practice("hunt"), gateway);
    const made = await screen.findByRole("button", { name: "made" });
    expect(screen.queryByText("make progress")).not.toBeInTheDocument();
    expect(await violationsIn(view.container)).toEqual([]);
    await user.click(made);
    expect(made).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "progress" }));
    await user.click(check());
    expect(await result("right")).toBeVisible();
    expect(screen.getByText(col("practice.answer", { phrase: "make progress" }))).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({
      card_id: phraseId(1),
      memory: "read",
      game: "flashcard",
      rating: "good",
    });
  });

  test("hunt is wrong with a word too many", async () => {
    const user = userEvent.setup();
    const gateway = withPhrases(learned(1));
    open(practice("hunt"), gateway);
    for (const word of ["made", "good", "progress"]) {
      await user.click(await screen.findByRole("button", { name: word }));
    }
    await user.click(check());
    expect(await result("wrong")).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps[0]).toMatchObject({ rating: "again", memory: "read" });
    });
  });

  test("a determiner between the words may be chosen too", async () => {
    const user = userEvent.setup();
    const phrase = learned(1, {
      phrase: "take decision",
      variants: [],
      contexts: makePhrase(1).contexts.map((context) => ({
        ...context,
        sentence: "She took the decision.",
      })),
    });
    open(practice("hunt"), withPhrases(phrase));
    for (const word of ["took", "the", "decision"]) {
      await user.click(await screen.findByRole("button", { name: word }));
    }
    await user.click(check());
    expect(await result("right")).toBeVisible();
  });

  test.each([
    ["fix", "practice.fixLabel"],
    ["fill", "practice.fillLabel"],
    ["write", "practice.writeLabel"],
  ])("%s uses the phrase", async (kind, label) => {
    const user = userEvent.setup();
    const gateway = withPhrases(learned(1));
    open(practice(kind), gateway);
    const input = await box(col(label));
    await user.type(input, kind === "write" ? "We make headway." : "Make headway.");
    await user.click(check());
    expect(await result("right")).toBeVisible();
    await user.click(screen.getByRole("button", { name: col("practice.next") }));
    expect(await screen.findByText(col("practice.score", { right: 1, total: 1 }))).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps).toHaveLength(1);
    });
    expect(gateway.vocabulary.sentOps[0]).toMatchObject({
      memory: "use",
      game: "flashcard",
      rating: "good",
    });
    await user.click(screen.getByRole("button", { name: col("practice.again") }));
    expect(await box(col(label))).toHaveValue("");
  });

  test("fill blanks every word and takes one typo as wrong", async () => {
    const user = userEvent.setup();
    const gateway = withPhrases(learned(1));
    const view = open(practice("fill"), gateway);
    const input = await box(col("practice.fillLabel"));
    expect(screen.getByText("We ____ good ____ today.")).toBeVisible();
    expect(view.container.innerHTML).not.toContain("make progress");
    await user.type(input, "make progres");
    await user.click(check());
    expect(await result("wrong")).toBeVisible();
    expect(screen.getByText(col("practice.almost"))).toBeVisible();
    await waitFor(() => {
      expect(gateway.vocabulary.sentOps[0]).toMatchObject({ rating: "again" });
    });
  });

  test("fix shows the wrong pairing", async () => {
    open(practice("fix"), withPhrases(learned(1)));
    expect(await screen.findByText(col("practice.fix", { wrong: "do progress" }))).toBeVisible();
  });
});

describe("f07_r27_only_learned_phrases_are_practised", () => {
  test("phrases in steps or suspended are not asked", async () => {
    const gateway = withPhrases(
      makePhrase(1, { step: "recall" }),
      learned(2, { state: "suspended" }),
    );
    open(practice("write"), gateway);
    expect(await screen.findByText(col("practice.none"))).toBeVisible();
    expect(screen.getByRole("link", { name: col("practice.study") })).toHaveAttribute(
      "href",
      "/vocabulary/collocations/study",
    );
    expect(gateway.calls.filter((call) => /collocations\/0192/.test(call.path))).toEqual([]);
  });

  test("at most 32 phrases are read when none fits", async () => {
    const phrases = Array.from({ length: 40 }, (_, i) => learned(i + 1, { wrong_pairing: null }));
    const gateway = withPhrases(...phrases);
    open(practice("fix"), gateway);
    expect(await screen.findByText(col("practice.none"))).toBeVisible();
    expect(gateway.calls.filter((call) => /collocations\/0192/.test(call.path))).toHaveLength(32);
  });

  test("a round asks eight and reads no more than it needs", async () => {
    const phrases = Array.from({ length: 20 }, (_, i) => learned(i + 1));
    const gateway = withPhrases(...phrases);
    open(practice("write"), gateway);
    expect(
      await screen.findByText(col("practice.progress", { current: 1, total: 8 })),
    ).toBeVisible();
    expect(gateway.calls.filter((call) => /collocations\/0192/.test(call.path))).toHaveLength(8);
  });
});

test("f07_r20_an_exam_hides_every_phrase: exercises", async () => {
  const gateway = withPhrases(learned(1));
  gateway.script(`GET /api/v1/collocations/${phraseId(1)}`, exam);
  const view = open(practice("write"), gateway);
  expect(await screen.findByText(en("lock.title"))).toBeVisible();
  expect(view.container.textContent).not.toContain("make progress");
});

test("an unknown exercise is not found", async () => {
  open(practice("listen"));
  expect(await screen.findByRole("heading", { name: /not found/i })).toBeVisible();
});
