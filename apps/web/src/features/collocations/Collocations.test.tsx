import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { makePhrase, phraseId } from "../../test/fake-collocations";
import { makeItem } from "../../test/fake-vocabulary";
import { col, en, heading, open, signedIn } from "../../test/vocab-harness";

const LIST = "GET /api/v1/collocations";
const exam = { status: 409, code: "EXAM_IN_PROGRESS" };
const TAB = "/vocabulary/collocations";
const card = (n: number) => `${TAB}/${phraseId(n)}`;

function withPhrases(...phrases: ReturnType<typeof makePhrase>[]) {
  const gateway = signedIn();
  gateway.collocations.phrases = phrases;
  return gateway;
}

async function fillAdd(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("button", { name: col("add.button") }));
  const dialog = await screen.findByRole("dialog", { name: col("add.title") });
  const box = (name: string) => within(dialog).getByRole("textbox", { name });
  await user.type(box(col("add.phrase")), "make progress");
  await user.selectOptions(
    within(dialog).getByRole("combobox", { name: col("add.pattern") }),
    "verb_noun",
  );
  await user.type(box(col("add.meaningVi")), "tien bo");
  await user.type(box(col("add.example")), "We made progress.");
  await user.selectOptions(
    within(dialog).getByRole("combobox", { name: col("add.l1") }),
    "different",
  );
  await user.type(box(col("add.wrongPairing")), "do progress");
  await user.type(box(col("add.variants")), "make headway{Enter}");
  await user.click(within(dialog).getByRole("button", { name: col("add.save") }));
  return dialog;
}

describe("tab", () => {
  test("phrases are listed, filtered and loaded further", async () => {
    const user = userEvent.setup();
    const phrases = Array.from({ length: 22 }, (_, i) =>
      makePhrase(i + 1, { phrase: `phrase ${String(i + 1)}`, l1_match: "same" }),
    );
    phrases[0] = makePhrase(1, { phrase: "take part", step: "done", l1_match: "different" });
    open(TAB, withPhrases(...phrases));
    const list = await screen.findByRole("list", { name: col("list.label") });
    expect(within(list).getAllByRole("listitem")).toHaveLength(20);
    const first = within(list).getAllByRole("listitem")[0] as HTMLElement;
    expect(within(first).getByText(col("different"))).toBeVisible();
    expect(within(first).getByText(col("step.done"))).toBeVisible();
    expect(within(first).getByRole("link", { name: "take part" })).toHaveAttribute("href", card(1));
    await user.click(screen.getByRole("button", { name: col("list.more") }));
    await waitFor(() => {
      expect(within(list).getAllByRole("listitem")).toHaveLength(22);
    });
    await user.click(screen.getByRole("checkbox", { name: col("list.different") }));
    await waitFor(() => {
      expect(screen.queryByRole("link", { name: "phrase 2" })).not.toBeInTheDocument();
    });
    await user.selectOptions(screen.getByRole("combobox", { name: col("list.state") }), "known");
    expect(await screen.findByText(col("list.noMatch"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: col("list.clear") }));
    expect(await screen.findByRole("link", { name: "phrase 2" })).toBeVisible();
  });

  test("f07_r29_progress_shows_repeated_wrong_pairs", async () => {
    const gateway = withPhrases(makePhrase(1));
    gateway.collocations.progress = {
      learning: 4,
      remembered: 7,
      used_in_writing: 0,
      wrong_pairs: [
        { collocation_id: phraseId(1), phrase: "make progress", typed: "do progress", count: 3 },
      ],
    };
    const view = open(TAB, gateway);
    expect(await screen.findByText(col("progress.learning", { count: 4 }))).toBeVisible();
    expect(screen.getByText(col("progress.remembered", { count: 7 }))).toBeVisible();
    const pair = screen.getByRole("link", {
      name: col("progress.wrongItem", { typed: "do progress", phrase: "make progress", count: 3 }),
    });
    expect(pair).toHaveAttribute("href", card(1));
    expect(screen.getByRole("main").textContent).not.toMatch(/used in writing|writing:/i);
    expect(await violationsIn(view.container)).toEqual([]);
  });

  test("f07_r20_add_edit_delete_restore: a new phrase opens its card", async () => {
    const user = userEvent.setup();
    const gateway = withPhrases();
    const view = open(TAB, gateway);
    expect(await screen.findByText(col("list.empty"))).toBeVisible();
    await fillAdd(user);
    expect(await heading("make progress")).toBeVisible();
    expect(view.router.state.location.pathname).toBe(card(901));
    expect(gateway.collocations.created[0]).toEqual({
      phrase: "make progress",
      pattern: "verb_noun",
      meaning_vi: "tien bo",
      example: "We made progress.",
      l1_match: "different",
      wrong_pairing: "do progress",
      variants: ["make headway"],
    });
  });

  test("f07_r20_add_edit_delete_restore: a saved phrase is merged and says so", async () => {
    const user = userEvent.setup();
    const gateway = withPhrases(makePhrase(1));
    gateway.collocations.mergeInto = phraseId(1);
    open(TAB, gateway);
    await fillAdd(user);
    expect(await screen.findByText(col("card.merged"))).toBeVisible();
  });

  test("f07_r20_add_edit_delete_restore: field errors sit at their fields", async () => {
    const user = userEvent.setup();
    const gateway = withPhrases();
    gateway.collocations.refuseNext = [
      { field: "phrase", code: "INVALID" },
      { field: "example", code: "PHRASE_NOT_IN_SENTENCE" },
    ];
    open(TAB, gateway);
    const dialog = await fillAdd(user);
    expect(await within(dialog).findByText(col("error.phrase"))).toBeVisible();
    expect(within(dialog).getByText(col("error.notInSentence"))).toBeVisible();
    expect(within(dialog).getByRole("textbox", { name: col("add.phrase") })).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    gateway.collocations.refuseNext = [{ field: "contexts", code: "TOO_MANY" }];
    await user.click(within(dialog).getByRole("button", { name: col("add.save") }));
    expect(await within(dialog).findByText(col("error.full"))).toBeVisible();
  });
});

describe("card", () => {
  const edit = (field: string) => col("card.edit", { field: col(`card.field.${field}`) });

  test("f07_r20_add_edit_delete_restore: fields, conflict, delete and undo", async () => {
    const user = userEvent.setup();
    const gateway = withPhrases(makePhrase(1));
    open(card(1), gateway);
    expect(await heading("make progress")).toBeVisible();
    expect(screen.getByText("We made good progress today.")).toBeVisible();

    await user.click(screen.getByRole("button", { name: edit("meaning_en") }));
    const box = screen.getByRole("textbox", { name: col("card.field.meaning_en") });
    await user.clear(box);
    await user.type(box, "to get better");
    gateway.collocations.conflictNext = "meaning_en";
    await user.click(screen.getByRole("button", { name: col("card.save") }));
    expect(await screen.findByText(col("card.conflict"))).toBeVisible();
    expect(box).toHaveValue("to get better");
    await user.click(screen.getByRole("button", { name: col("card.save") }));
    expect(await screen.findByRole("button", { name: edit("meaning_en") })).toHaveFocus();
    expect(gateway.collocations.edits.map((ops) => ops[0]?.["base_revision"])).toEqual([2, 3]);

    await user.click(screen.getByRole("button", { name: edit("variants") }));
    await user.type(
      screen.getByRole("textbox", { name: col("card.field.variants") }),
      "make headway",
    );
    await user.click(screen.getByRole("button", { name: col("card.save") }));
    await waitFor(() => {
      expect(gateway.collocations.edits.at(-1)).toEqual([
        { field: "variants", base_revision: 0, value: ["make headway"] },
      ]);
    });

    await user.selectOptions(screen.getByRole("combobox", { name: col("card.state") }), "known");
    await waitFor(() => {
      expect(gateway.collocations.edits.at(-1)).toEqual([
        { field: "state", base_revision: 0, value: "known" },
      ]);
    });

    await user.click(screen.getByRole("button", { name: col("card.delete") }));
    await user.click(screen.getByRole("button", { name: col("card.deleteConfirm") }));
    expect(await screen.findByText(col("list.deleted", { phrase: "make progress" }))).toBeVisible();
    await user.click(screen.getByRole("button", { name: col("list.undo") }));
    expect(await screen.findByText(col("list.restored"))).toBeVisible();
    expect(await screen.findByRole("link", { name: "make progress" })).toBeVisible();
  });

  test("a phrase that is not there shows the not found state", async () => {
    open(card(7));
    expect(await screen.findByText(col("card.notFound"))).toBeVisible();
  });

  test("f07_r20_a_phrase_in_the_queue_opens_its_own_page", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.queue = [
      makeItem(1, { kind: "collocation" }, { meaning: { vi: null, en: null } }),
    ];
    open("/vocabulary/review", gateway);
    await user.click(await screen.findByRole("button", { name: en("session.show") }));
    expect(screen.getByRole("link", { name: en("session.openCard") })).toHaveAttribute(
      "href",
      `${TAB}/${gateway.vocabulary.queue[0]?.card_id ?? ""}`,
    );
  });
});

describe("exam", () => {
  test("f07_r20_an_exam_hides_every_phrase: the list and its progress", async () => {
    const gateway = withPhrases(makePhrase(1));
    gateway.script(LIST, exam);
    const view = open(TAB, gateway);
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(view.container.textContent).not.toContain("make progress");
  });

  test("f07_r20_an_exam_hides_every_phrase: the card", async () => {
    const gateway = withPhrases(makePhrase(1));
    gateway.script(`GET /api/v1/collocations/${phraseId(1)}`, exam);
    const view = open(card(1), gateway);
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(view.container.textContent).not.toContain("make progress");
  });

  test("f07_r20_an_exam_hides_every_phrase: a write from the card", async () => {
    const user = userEvent.setup();
    const gateway = withPhrases(makePhrase(1));
    gateway.script(`PATCH /api/v1/collocations/${phraseId(1)}`, exam);
    const view = open(card(1), gateway);
    await heading("make progress");
    await user.selectOptions(screen.getByRole("combobox", { name: col("card.state") }), "known");
    expect(await screen.findByText(en("lock.title"))).toBeVisible();
    expect(view.container.textContent).not.toContain("make progress");
  });
});
