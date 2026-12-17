import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../test/a11y";
import { makePhrase, makeSessionItem, phraseId } from "../../test/fake-collocations";
import type { FakeCollocations } from "../../test/fake-collocations";
import { col, open, signedIn } from "../../test/vocab-harness";

afterEach(() => {
  vi.useRealTimers();
});

const SUGGEST = "GET /api/v1/collocations/suggestions";
const CREDIT = "DANTE (Lexical Computing), CC BY 4.0";
const SECTION = "0192e1b4-2a6d-7c80-8f44-6b7a9c7a0001";
const SENTENCE = "0192e1b4-2a6d-7c80-8f44-6b7a9c7b0001";

type Suggestion = FakeCollocations["suggestions"][number]["items"][number];

const suggestion = (overrides: Partial<Suggestion> = {}): Suggestion => ({
  phrase: "raise awareness",
  pattern: "verb_noun",
  meaning_vi: "g\u00e2y ch\u00fa \u00fd",
  l1_match: "same",
  evidence: "The campaign aims to raise awareness.",
  source_ref: { section_id: SECTION, sentence_id: SENTENCE },
  flags: [],
  ...overrides,
});

const answer = (items: Suggestion[], pending = false, attribution: string | null = CREDIT) => ({
  items,
  pending,
  attribution,
});

const block = () => screen.findByRole("region", { name: col("lessons.title") });
const save = (phrase: string) =>
  screen.getByRole("button", { name: col("lessons.save", { phrase }) });

const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

describe("f07_r22_suggestions_show_their_credit", () => {
  test("pending, then items with the credit; saving sends the exact body", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTime(ms) });
    const gateway = signedIn();
    gateway.collocations.suggestions = [
      answer([], true, null),
      answer([suggestion({ flags: ["NEEDS_CHECK"] })]),
      answer([]),
    ];
    const { container } = open("/vocabulary/collocations", gateway);
    const region = within(await block());
    expect(await region.findByText(col("lessons.reading"))).toBeVisible();
    await advance(3000);
    expect(await region.findByText(CREDIT)).toBeVisible();
    expect(region.getByText("awareness", { selector: "mark" })).toBeVisible();
    expect(region.getByText("AI")).toBeVisible();
    expect(region.getByText(col("lessons.needsCheck"))).toBeVisible();
    expect(await violationsIn(container)).toEqual([]);
    await user.click(save("raise awareness"));
    expect(await region.findByRole("link", { name: "raise awareness" })).toBeVisible();
    await waitFor(() => {
      expect(region.getByRole("link", { name: "raise awareness" })).toHaveFocus();
    });
    expect(gateway.collocations.created).toEqual([
      {
        phrase: "raise awareness",
        pattern: "verb_noun",
        meaning_vi: "g\u00e2y ch\u00fa \u00fd",
        l1_match: "same",
        example: "The campaign aims to raise awareness.",
        source_kind: "listening",
        section_id: SECTION,
      },
    ]);
    await waitFor(() => {
      expect(gateway.count(SUGGEST)).toBe(3);
    });
  });

  test("a phrase that was already there links to it", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.collocations.phrases = [makePhrase(1)];
    gateway.collocations.mergeInto = phraseId(1);
    gateway.collocations.suggestions = [answer([suggestion()])];
    open("/vocabulary/collocations", gateway);
    const region = within(await block());
    await user.click(await region.findByRole("button", { name: /raise awareness/ }));
    expect(await region.findByRole("link", { name: "make progress" })).toHaveAttribute(
      "href",
      `/vocabulary/collocations/${phraseId(1)}`,
    );
  });

  test("it stops asking after twenty times and offers to check again", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTime(ms) });
    const gateway = signedIn();
    gateway.collocations.suggestions = [answer([], true, null)];
    open("/vocabulary/collocations", gateway);
    await block();
    for (let n = 0; n < 25; n += 1) {
      await advance(3000);
    }
    expect(gateway.count(SUGGEST)).toBe(21);
    await user.click(screen.getByRole("button", { name: col("checkAgain") }));
    await waitFor(() => {
      expect(gateway.count(SUGGEST)).toBe(22);
    });
  });

  test("nothing to suggest is one line, a failure stays in the block, an exam locks", async () => {
    const user = userEvent.setup();
    const empty = signedIn();
    const first = open("/vocabulary/collocations", empty);
    expect(await screen.findByText(col("lessons.none"))).toBeVisible();
    first.unmount();

    const failing = signedIn();
    failing.collocations.suggestions = [answer([suggestion()])];
    failing.script(SUGGEST, { status: 500, code: "INTERNAL" });
    const second = open("/vocabulary/collocations", failing);
    const region = within(await block());
    await user.click(await region.findByRole("button", { name: col("retry") }));
    expect(await region.findByText(CREDIT)).toBeVisible();
    second.unmount();

    const locked = signedIn();
    locked.script(SUGGEST, { status: 409, code: "EXAM_IN_PROGRESS" });
    open("/vocabulary/collocations", locked);
    expect(
      await screen.findByText("Word meanings are locked until you submit the exam."),
    ).toBeVisible();
    expect(screen.queryByRole("region", { name: col("lessons.title") })).not.toBeInTheDocument();
  });
});

const ready = {
  sentence: "We made good progress.",
  state: "ready" as const,
  label: "AI" as const,
  verdict: "needs_work" as const,
  comment: { vi: null, en: "Say which progress." },
  suggestion: "We made good progress on the report.",
};
const pending = { sentence: ready.sentence, state: "pending" as const, label: "AI" as const };

describe("f07_r23_the_ai_comment_is_followed", () => {
  const card = `/vocabulary/collocations/${phraseId(1)}`;

  test("pending, then ready, with the sentence it is about", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = signedIn();
    gateway.collocations.phrases = [makePhrase(1)];
    gateway.collocations.checks = [pending, ready];
    open(card, gateway);
    expect(await screen.findByText(col("check.pending"))).toBeVisible();
    await advance(3000);
    expect(await screen.findByText(col("check.verdict.needs_work"))).toBeVisible();
    expect(screen.getByText(ready.sentence)).toBeVisible();
    expect(screen.getByText("Say which progress.")).toBeVisible();
    expect(screen.getByText(col("check.suggestion", { text: ready.suggestion }))).toBeVisible();
    expect(screen.getByText(col("check.opinion"))).toBeVisible();
    expect(screen.getByText("AI")).toBeVisible();
  });

  test("a failed check says so, and twenty polls are the most", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = signedIn();
    gateway.collocations.phrases = [makePhrase(1)];
    gateway.collocations.checks = [{ ...pending, state: "failed" }];
    const first = open(card, gateway);
    expect(await screen.findByText(col("check.failed"))).toBeVisible();
    first.unmount();

    const slow = signedIn();
    slow.collocations.phrases = [makePhrase(1)];
    slow.collocations.checks = [pending];
    open(card, slow);
    await screen.findByText(col("check.pending"));
    for (let n = 0; n < 25; n += 1) {
      await advance(3000);
    }
    expect(slow.count(`GET /api/v1/collocations/${phraseId(1)}`)).toBe(21);
    expect(screen.getByRole("button", { name: col("checkAgain") })).toBeVisible();
  });

  test.each([
    ["the sentence just sent", "We made  good progress. ", true],
    ["another sentence", "They make progress slowly.", false],
  ])("after a produce answer: %s", async (_name, typed, shown) => {
    const user = userEvent.setup();
    const gateway = signedIn();
    const phrase = makePhrase(1, { step: "produce" });
    gateway.collocations.phrases = [phrase];
    gateway.collocations.session = [makeSessionItem(phrase, "produce")];
    gateway.collocations.checks = [ready];
    open("/vocabulary/collocations/study", gateway);
    await user.type(await screen.findByRole("textbox"), typed);
    await user.click(screen.getByRole("button", { name: col("study.check") }));
    await screen.findByRole("button", { name: col("study.next") });
    await waitFor(() => {
      expect(gateway.count(`GET /api/v1/collocations/${phraseId(1)}`)).toBe(1);
    });
    if (shown) {
      expect(await screen.findByText("Say which progress.")).toBeVisible();
    } else {
      expect(screen.queryByText("Say which progress.")).not.toBeInTheDocument();
    }
  });
});
