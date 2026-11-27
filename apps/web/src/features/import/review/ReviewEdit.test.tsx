import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { FakeGateway } from "../../../test/fake-gateway";
import { renderApp } from "../../../test/render-app";
import { makeQuestion, seedPreview } from "../../../test/section-fixtures";
import { setViewport } from "../../../test/viewport";
import { queueStorageKey } from "./edit-queue";

beforeEach(() => {
  setViewport(1280);
});
afterEach(() => {
  vi.restoreAllMocks();
});

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

function setup(
  options: Parameters<typeof seedPreview>[1] = {},
  gateway = new FakeGateway({ signedIn: true }),
) {
  const id = seedPreview(gateway, options);
  return { gateway, id, sections: gateway.content.sections };
}

function open(gateway: FakeGateway, id: string) {
  return renderApp({ path: `/import/${id}/preview`, gateway, language: "en" });
}

function cardOf(number: number): HTMLElement {
  const found = document.querySelector<HTMLElement>(`li[data-question="${String(number)}"]`);
  if (found === null) {
    throw new Error(`No card for question ${String(number)}`);
  }
  return found;
}

async function startEdit(user: ReturnType<typeof userEvent.setup>, number: number) {
  await user.click(within(cardOf(number)).getByRole("button", { name: "Edit answer" }));
}

async function replaceAnswer(
  user: ReturnType<typeof userEvent.setup>,
  number: number,
  value: string,
) {
  await startEdit(user, number);
  const field = within(cardOf(number)).getByLabelText(`Answer 1 of question ${String(number)}`);
  await user.clear(field);
  await user.type(field, value);
  await user.click(within(cardOf(number)).getByRole("button", { name: "Save" }));
}

const FLAGGED = [
  makeQuestion(5, { flags: ["NEEDS_CHECK_OCR"] }),
  makeQuestion(12, { flags: ["NO_ANSWER"] }),
  makeQuestion(31, { flags: ["NEEDS_CHECK_OCR"] }),
];
const FLAG_WARNINGS = [
  { code: "NEEDS_CHECK_OCR", question: 5 },
  { code: "NO_ANSWER", question: 12 },
  { code: "NEEDS_CHECK_OCR", question: 31 },
  {
    code: "NO_READING_TIME",
    part: 1,
    suggestion: { op: "insert_silence" as const, at_ms: 0, duration_ms: 30_000 },
  },
];

test("f01_r14_next_visits_every_warning", async () => {
  const { gateway, id } = setup({ questions: FLAGGED, warnings: FLAG_WARNINGS });
  open(gateway, id);
  const user = userEvent.setup();
  expect(await screen.findByText("Items to check: 3")).toBeInTheDocument();
  const next = screen.getByRole("button", { name: "Next" });
  const visited: string[] = [];
  for (let press = 0; press < 3; press += 1) {
    await user.click(next);
    visited.push(
      document.querySelector("li[aria-current='true']")?.getAttribute("data-question") ?? "",
    );
  }
  expect(visited).toEqual(["5", "12", "31"]);
  expect(screen.getByText("Item 3 of 3: question 31")).toBeInTheDocument();
  expect(screen.getByText("3 of 3")).toBeInTheDocument();
  await user.click(next);
  expect(cardOf(5)).toHaveAttribute("aria-current", "true");
  expect(within(cardOf(5)).getByRole("button", { name: /Question 5/ })).toHaveFocus();
  await user.click(screen.getByRole("button", { name: "Previous" }));
  expect(cardOf(31)).toHaveAttribute("aria-current", "true");
});

test("f01_r14_missing_question_is_in_the_walk", async () => {
  const { gateway, id } = setup({
    questions: [makeQuestion(1), makeQuestion(38)],
    warnings: [{ code: "MISSING_QUESTION", question: 37 }],
  });
  open(gateway, id);
  const user = userEvent.setup();
  expect(await screen.findByText("Items to check: 1")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Next" }));
  const placeholder = cardOf(37);
  expect(placeholder).toHaveAttribute("aria-current", "true");
  expect(
    within(placeholder).getByText("Question 37 was not found on the page."),
  ).toBeInTheDocument();
  expect(
    within(placeholder).queryByRole("button", { name: "Edit answer" }),
  ).not.toBeInTheDocument();
});

test("f01_r14_zero_warnings_message", async () => {
  const { gateway, id } = setup();
  open(gateway, id);
  expect(await screen.findByText("Nothing left to check")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Next" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Previous" })).toBeDisabled();
});

test("f01_r18_edit_variants_queues_set_answer", async () => {
  const { gateway, id, sections } = setup({
    questions: [
      makeQuestion(12, {
        answers: {
          effective: { source: "original", accepted: ["library"], group: null },
          ai: null,
          user: null,
        },
      }),
    ],
  });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  await startEdit(user, 12);
  const card = cardOf(12);
  expect(within(card).getByText("1 of 20 answers")).toBeInTheDocument();
  await user.click(within(card).getByRole("button", { name: "Add an answer" }));
  await user.type(within(card).getByLabelText("Answer 2 of question 12"), "the library");
  await user.click(within(card).getByRole("button", { name: "Save" }));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  const call = sections.editCalls[0];
  expect(call?.ifMatch).toBe('W/"7"');
  expect(call?.key).toMatch(UUID);
  const op = (call?.body as { ops: Record<string, unknown>[] }).ops[0];
  expect(op).toMatchObject({
    op: "set_answer",
    question: 12,
    accepted: ["library", "the library"],
  });
  expect(op?.["op_id"]).toMatch(UUID);
  await waitFor(() => {
    expect(within(cardOf(12)).getByText("the library")).toBeInTheDocument();
  });
  expect(within(cardOf(12)).getByText("You")).toBeInTheDocument();
  expect(await screen.findByText("Saved")).toBeInTheDocument();
  expect(sections.sectionOf(id)?.revision).toBe(8);
});

test("f01_r18_variant_checks_before_sending", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(12)] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  await startEdit(user, 12);
  const card = cardOf(12);
  const save = () => within(card).getByRole("button", { name: "Save" });
  const first = within(card).getByLabelText("Answer 1 of question 12");

  fireEvent.change(first, { target: { value: "  " } });
  await user.click(save());
  expect(await within(card).findByText("Answer 1 is empty.")).toBeInTheDocument();

  fireEvent.change(first, { target: { value: "x".repeat(201) } });
  await user.click(save());
  expect(
    await within(card).findByText("Answer 1 is longer than 200 characters."),
  ).toBeInTheDocument();

  fireEvent.change(first, { target: { value: "Library" } });
  await user.click(within(card).getByRole("button", { name: "Add an answer" }));
  fireEvent.change(within(card).getByLabelText("Answer 2 of question 12"), {
    target: { value: " library " },
  });
  await user.click(save());
  expect(
    await within(card).findByText("Answer 2 is the same as an earlier one."),
  ).toBeInTheDocument();

  for (let n = 3; n <= 21; n += 1) {
    await user.click(within(card).getByRole("button", { name: "Add an answer" }));
  }
  for (let n = 1; n <= 21; n += 1) {
    fireEvent.change(within(card).getByLabelText(`Answer ${String(n)} of question 12`), {
      target: { value: `variant ${String(n)}` },
    });
  }
  await user.click(save());
  expect(await within(card).findByText("At most 20 answers.")).toBeInTheDocument();
  expect(sections.editCalls).toHaveLength(0);
});

test("f01_r18_mark_checked_clears_flag", async () => {
  const { gateway, id, sections } = setup({
    questions: [makeQuestion(12, { flags: ["NEEDS_CHECK_OCR"] })],
    warnings: [{ code: "NEEDS_CHECK_OCR", question: 12 }],
  });
  open(gateway, id);
  const user = userEvent.setup();
  expect(await screen.findByText("Items to check: 1")).toBeInTheDocument();
  expect(within(cardOf(12)).getByText("Needs check")).toBeInTheDocument();
  await user.click(within(cardOf(12)).getByRole("button", { name: "Mark as checked" }));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect((sections.editCalls[0]?.body as { ops: unknown[] }).ops[0]).toMatchObject({
    op: "clear_flag",
    question: 12,
    flag: "NEEDS_CHECK_OCR",
  });
  expect(within(cardOf(12)).queryByText("Needs check")).not.toBeInTheDocument();
  expect(await screen.findByText("Nothing left to check")).toBeInTheDocument();
});

test("f01_r07_ai_answer_is_labelled_and_can_be_used", async () => {
  const { gateway, id, sections } = setup({
    questions: [
      makeQuestion(3, {
        answers: {
          effective: { source: "ai", accepted: ["guess"], group: null },
          ai: { accepted: ["guess"] },
          user: null,
        },
      }),
      makeQuestion(4, {
        answers: {
          effective: { source: "original", accepted: ["book answer"], group: null },
          ai: { accepted: ["ai answer", "ai other"] },
          user: null,
        },
      }),
    ],
  });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 3/);
  expect(
    within(cardOf(3)).getByText("Written by AI: check it before you finish."),
  ).toBeInTheDocument();
  expect(within(cardOf(3)).getByText("AI answer")).toBeInTheDocument();
  expect(
    within(cardOf(3)).queryByRole("button", { name: "Use this answer" }),
  ).not.toBeInTheDocument();
  expect(within(cardOf(4)).getByText("AI suggests: ai answer, ai other")).toBeInTheDocument();
  await user.click(within(cardOf(4)).getByRole("button", { name: "Use this answer" }));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect((sections.editCalls[0]?.body as { ops: unknown[] }).ops[0]).toMatchObject({
    op: "set_answer",
    question: 4,
    accepted: ["ai answer", "ai other"],
  });
});

const GROUPED_7 = {
  flags: ["NEEDS_CHECK_OCR"],
  answers: {
    effective: {
      source: "original",
      accepted: ["fish"],
      group: {
        id: "0192f3c0-0000-7000-8000-0000000000d1",
        questions: [7, 8],
        accepted_set: ["fish", "chips"],
        order: "any",
      },
    },
    ai: { accepted: ["chips"] },
    user: null,
  },
} satisfies Parameters<typeof makeQuestion>[1];

test("f01_r07_group_answers_show_either_order", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(7, GROUPED_7)] });
  open(gateway, id);
  await screen.findByText(/Prompt of question 7/);
  const card = cardOf(7);
  expect(within(card).getByText(/Answers of this group: fish, chips\./)).toBeInTheDocument();
  expect(
    within(card).getByText(/These answers can be given in either order\./),
  ).toBeInTheDocument();
  expect(
    within(card).getByText("Answers in a group cannot be changed here yet."),
  ).toBeInTheDocument();
  expect(within(card).queryByRole("button", { name: "Edit answer" })).not.toBeInTheDocument();
  expect(within(card).queryByRole("button", { name: "Use this answer" })).not.toBeInTheDocument();
  expect(within(card).getByRole("button", { name: "Mark as checked" })).toBeInTheDocument();
});

test("f01_r07_grouped_answer_refused_by_the_server_says_why", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(7, GROUPED_7)] });
  localStorage.setItem(
    queueStorageKey(gateway.me.id, id, "listening"),
    JSON.stringify({
      ops: [
        {
          op: "set_answer",
          op_id: "0192f3c0-0000-7000-8000-0000000000e7",
          question: 7,
          accepted: ["chips"],
        },
      ],
      batch: null,
    }),
  );
  open(gateway, id);
  await screen.findByText(/Prompt of question 7/);
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect(sections.editCalls[0]?.status).toBe(422);
  expect(
    await within(cardOf(7)).findByText("Answers in a group cannot be changed here yet.", {
      selector: "[role='alert']",
    }),
  ).toBeInTheDocument();
  expect(localStorage.getItem(queueStorageKey(gateway.me.id, id, "listening"))).toBeNull();
  expect(within(cardOf(7)).getByText("fish")).toBeInTheDocument();
});

test("f01_r14_reload_keeps_unsent_edit", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(12)] });
  gateway.script(`PATCH /api/v1/imports/${id}/sections/listening`, "network");
  const first = open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  await replaceAnswer(user, 12, "typed answer");
  expect(await screen.findByText("Not saved yet")).toBeInTheDocument();
  const key = queueStorageKey(gateway.me.id, id, "listening");
  expect(localStorage.getItem(key)).not.toBeNull();
  expect(sections.editCalls).toHaveLength(0);
  first.unmount();

  open(gateway, id);
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  await waitFor(() => {
    expect(within(cardOf(12)).getByText("typed answer")).toBeInTheDocument();
  });
  expect(localStorage.getItem(key)).toBeNull();
});

test("f01_r14_offline_edit_sent_when_online", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(12)] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  const onLine = vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  window.dispatchEvent(new Event("offline"));
  await replaceAnswer(user, 12, "first try");
  await replaceAnswer(user, 12, "second try");
  expect(await screen.findByText("Not saved yet: you are offline")).toBeInTheDocument();
  const stored = JSON.parse(
    localStorage.getItem(queueStorageKey(gateway.me.id, id, "listening")) ?? "null",
  ) as { ops: { accepted: string[] }[] };
  expect(stored.ops).toHaveLength(1);
  expect(stored.ops[0]?.accepted).toEqual(["second try"]);
  expect(sections.editCalls).toHaveLength(0);
  onLine.mockReturnValue(true);
  window.dispatchEvent(new Event("online"));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect(
    (sections.editCalls[0]?.body as { ops: { accepted: string[] }[] }).ops[0]?.accepted,
  ).toEqual(["second try"]);
});

test("f01_r14_stale_revision_reads_and_resends", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(12)] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  sections.bumpRevision(id);
  await replaceAnswer(user, 12, "late edit");
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(2);
  });
  expect(sections.editCalls.map((call) => call.status)).toEqual([412, 200]);
  expect(sections.editCalls.map((call) => call.ifMatch)).toEqual(['W/"7"', 'W/"8"']);
  const ids = sections.editCalls.map(
    (call) => (call.body as { ops: { op_id: string }[] }).ops[0]?.op_id,
  );
  expect(ids[0]).toBe(ids[1]);
  expect(sections.sectionOf(id)?.revision).toBe(9);
  await waitFor(() => {
    expect(within(cardOf(12)).getByText("late edit")).toBeInTheDocument();
  });
});

test("f01_r14_double_click_save_sends_once", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(12)] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  await startEdit(user, 12);
  const card = cardOf(12);
  const field = within(card).getByLabelText("Answer 1 of question 12");
  await user.clear(field);
  await user.type(field, "once only");
  await user.dblClick(within(card).getByRole("button", { name: "Save" }));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect((sections.editCalls[0]?.body as { ops: unknown[] }).ops).toHaveLength(1);
});

test("f01_r14_queue_is_per_user_and_import", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(12)] });
  const userA = gateway.me.id;
  const userB = "0192f3c0-0000-7000-8000-0000000000bb";
  localStorage.setItem(
    queueStorageKey(userA, id, "listening"),
    JSON.stringify({
      ops: [
        {
          op: "set_answer",
          op_id: "0192f3c0-0000-7000-8000-0000000000e1",
          question: 12,
          accepted: ["from user a"],
        },
      ],
      batch: null,
    }),
  );
  gateway.content.giveTo(id, userB);
  gateway.me = { ...gateway.me, id: userB };
  open(gateway, id);
  await screen.findByText(/Prompt of question 12/);
  expect(screen.queryByText("from user a")).not.toBeInTheDocument();
  expect(screen.getByText("answer 12")).toBeInTheDocument();
  expect(sections.editCalls).toHaveLength(0);
  expect(localStorage.getItem(queueStorageKey(userA, id, "listening"))).not.toBeNull();
});

test("f01_r14_server_422_names_the_question", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(1), makeQuestion(12)] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  const onLine = vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  window.dispatchEvent(new Event("offline"));
  await replaceAnswer(user, 1, "kept one");
  await replaceAnswer(user, 12, "refused one");
  sections.editScripts.push({
    status: 422,
    code: "VALIDATION_FAILED",
    errors: [{ field: "ops[1].accepted", code: "OUT_OF_RANGE" }],
  });
  onLine.mockReturnValue(true);
  window.dispatchEvent(new Event("online"));
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(2);
  });
  expect(await within(cardOf(12)).findByText("The value is out of range.")).toBeInTheDocument();
  const second = sections.editCalls[1]?.body as { ops: { question: number }[] };
  expect(second.ops.map((op) => op.question)).toEqual([1]);
  await waitFor(() => {
    expect(within(cardOf(1)).getByText("kept one")).toBeInTheDocument();
  });
  expect(within(cardOf(12)).queryByText("refused one")).not.toBeInTheDocument();
});

test("f01_r14_leave_with_unsent_edit_warns", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(12)] });
  gateway.script(`PATCH /api/v1/imports/${id}/sections/listening`, "network");
  const view = open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  await user.click(screen.getByRole("link", { name: "Back to the import progress" }));
  expect(await screen.findByText("Import")).toBeInTheDocument();
  view.unmount();

  const other = open(gateway, id);
  await screen.findByText(/Prompt of question 12/);
  await replaceAnswer(user, 12, "unsent");
  await screen.findByText("Not saved yet");
  await user.click(screen.getByRole("link", { name: "Back to the import progress" }));
  expect(await screen.findByText("Leave without saving?")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Stay" }));
  expect(screen.queryByText("Leave without saving?")).not.toBeInTheDocument();
  expect(other.router.state.location.pathname).toBe(`/import/${id}/preview`);
  await user.click(screen.getByRole("link", { name: "Back to the import progress" }));
  await user.click(await screen.findByRole("button", { name: "Leave" }));
  await waitFor(() => {
    expect(other.router.state.location.pathname).toBe(`/import/${id}`);
  });
});

test("f01_r06_undo_returns_old_state_and_nothing_to_undo", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(12)] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  await replaceAnswer(user, 12, "changed");
  await waitFor(() => {
    expect(within(cardOf(12)).getByText("changed")).toBeInTheDocument();
  });
  await screen.findByText("Saved");
  await user.click(screen.getByRole("button", { name: "Undo last change" }));
  await waitFor(() => {
    expect(within(cardOf(12)).getByText("answer 12")).toBeInTheDocument();
  });
  expect(within(cardOf(12)).getByText("Book")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Undo last change" }));
  expect(await screen.findByText("Nothing to undo")).toBeInTheDocument();
});

test("f01_r06_undo_is_disabled_while_changes_are_unsent", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(12)] });
  gateway.script(`PATCH /api/v1/imports/${id}/sections/listening`, "network");
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  await replaceAnswer(user, 12, "unsent");
  await screen.findByText("Not saved yet");
  expect(screen.getByRole("button", { name: "Undo last change" })).toBeDisabled();
});

test("f01_r14_refused_patch_drops_the_op_and_the_queue_is_empty", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(1), makeQuestion(12)] });
  const view = open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  sections.editScripts.push({ status: 404, code: "NOT_FOUND" });
  await replaceAnswer(user, 12, "refused edit");
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect(await within(cardOf(12)).findByText("The change could not be saved.")).toBeInTheDocument();
  await waitFor(() => {
    expect(within(cardOf(12)).queryByText("refused edit")).not.toBeInTheDocument();
  });
  expect(localStorage.getItem(queueStorageKey(gateway.me.id, id, "listening"))).toBeNull();
  expect(screen.getByRole("button", { name: "Undo last change" })).toBeEnabled();

  await replaceAnswer(user, 1, "later edit");
  await waitFor(() => {
    expect(within(cardOf(1)).getByText("later edit")).toBeInTheDocument();
  });
  const second = sections.editCalls[1]?.body as { ops: { question: number }[] };
  expect(second.ops.map((op) => op.question)).toEqual([1]);
  await user.click(screen.getByRole("link", { name: "Back to the import progress" }));
  expect(screen.queryByText("Leave without saving?")).not.toBeInTheDocument();
  await waitFor(() => {
    expect(view.router.state.location.pathname).toBe(`/import/${id}`);
  });
});

test("f01_r14_expired_session_keeps_the_op_for_later", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(12)] });
  const first = open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  sections.editScripts.push(
    { status: 401, code: "UNAUTHENTICATED" },
    { status: 401, code: "UNAUTHENTICATED" },
  );
  await replaceAnswer(user, 12, "kept edit");
  await waitFor(() => {
    expect(sections.editCalls.map((call) => call.status)).toEqual([401, 401]);
  });
  const key = queueStorageKey(gateway.me.id, id, "listening");
  expect(localStorage.getItem(key)).not.toBeNull();
  expect(within(cardOf(12)).getByText("kept edit")).toBeInTheDocument();
  expect(within(cardOf(12)).queryByRole("alert")).not.toBeInTheDocument();
  first.unmount();

  open(gateway, id);
  await waitFor(() => {
    expect(sections.editCalls.map((call) => call.status)).toEqual([401, 401, 200]);
  });
  await waitFor(() => {
    expect(localStorage.getItem(key)).toBeNull();
  });
  expect(within(cardOf(12)).getByText("kept edit")).toBeInTheDocument();
});

test("f01_r14_server_busy_keeps_the_op_for_later", async () => {
  const { gateway, id, sections } = setup({ questions: [makeQuestion(12)] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  sections.editScripts.push({ status: 503, code: "UNAVAILABLE" });
  await replaceAnswer(user, 12, "kept edit");
  await waitFor(() => {
    expect(sections.editCalls).toHaveLength(1);
  });
  expect(localStorage.getItem(queueStorageKey(gateway.me.id, id, "listening"))).not.toBeNull();
  expect(within(cardOf(12)).getByText("kept edit")).toBeInTheDocument();
});
