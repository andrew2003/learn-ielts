import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { violationsIn } from "../../../test/a11y";
import { installFakeAudio } from "../../../test/fake-audio";
import type { FakeAudioControl } from "../../../test/fake-audio";
import { FakeGateway } from "../../../test/fake-gateway";
import { renderApp } from "../../../test/render-app";
import { makeQuestion, seedPreview } from "../../../test/section-fixtures";
import { setViewport } from "../../../test/viewport";
import { i18n } from "../../../i18n/setup";
import { clearPeakCache } from "./peaks";

let control: FakeAudioControl;

beforeEach(() => {
  setViewport(1280);
  localStorage.clear();
  control = installFakeAudio();
  clearPeakCache();
});
afterEach(() => {
  vi.restoreAllMocks();
  control.restore();
});

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const COMPLETE = /^\/api\/v1\/imports\/[^/]+\/complete$/;

const FLAGGED = [
  makeQuestion(5, { flags: ["NEEDS_CHECK_OCR"] }),
  makeQuestion(12, { flags: ["NO_ANSWER"] }),
  makeQuestion(31, { flags: ["NEEDS_CHECK_OCR"] }),
];
const HINT = {
  code: "NO_READING_TIME",
  part: 1,
  suggestion: { op: "insert_silence" as const, at_ms: 0, duration_ms: 30_000 },
};

function setup(
  options: Parameters<typeof seedPreview>[1] = {},
  gateway = new FakeGateway({ signedIn: true }),
) {
  const id = seedPreview(gateway, options);
  return { gateway, id };
}

function open(gateway: FakeGateway, id: string, language: "en" | "vi" = "en") {
  return renderApp({ path: `/import/${id}/preview`, gateway, language });
}

const completeCalls = (gateway: FakeGateway) =>
  gateway.calls.filter((call) => COMPLETE.test(call.path));

async function pressFinish(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("button", { name: "Finish" }));
  return screen.findByRole("dialog");
}

test("f01_r03_finish_with_warnings_needs_confirmation", async () => {
  const { gateway, id } = setup({ questions: FLAGGED });
  open(gateway, id);
  const user = userEvent.setup();
  const dialog = await pressFinish(user);
  expect(within(dialog).getByText(/Items still to check: 3/)).toBeInTheDocument();
  const confirm = within(dialog).getByRole("button", { name: "Finish the test" });
  expect(confirm).toBeDisabled();
  await user.click(within(dialog).getByRole("checkbox", { name: /I understand/ }));
  expect(confirm).toBeEnabled();
  await user.click(confirm);
  expect(await screen.findByText("The test is made.")).toBeInTheDocument();
  expect(completeCalls(gateway)).toHaveLength(1);
  expect(completeCalls(gateway)[0]?.body).toEqual({
    visibility: "private",
    confirm_warnings: true,
  });
  expect(completeCalls(gateway)[0]?.key).toMatch(UUID);
});

test("f01_r03_finish_without_warnings_has_no_checkbox", async () => {
  const { gateway, id } = setup();
  open(gateway, id);
  const user = userEvent.setup();
  const dialog = await pressFinish(user);
  expect(within(dialog).queryByRole("checkbox")).not.toBeInTheDocument();
  const confirm = within(dialog).getByRole("button", { name: "Finish the test" });
  expect(confirm).toBeEnabled();
  await user.click(confirm);
  await screen.findByText("The test is made.");
  expect(completeCalls(gateway)[0]?.body).toEqual({
    visibility: "private",
    confirm_warnings: false,
  });
});

test("f01_r03_hint_does_not_block_finish", async () => {
  const { gateway, id } = setup({ warnings: [HINT] });
  open(gateway, id);
  const user = userEvent.setup();
  expect(await screen.findByText("Nothing left to check")).toBeInTheDocument();
  const dialog = await pressFinish(user);
  expect(within(dialog).queryByRole("checkbox")).not.toBeInTheDocument();
});

test("f01_r03_questions_keep_their_label", async () => {
  const { gateway, id } = setup({ questions: FLAGGED });
  open(gateway, id);
  const user = userEvent.setup();
  const dialog = await pressFinish(user);
  await user.click(within(dialog).getByRole("checkbox"));
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  expect(await screen.findByText(/keep the "Needs check" label: 3/)).toBeInTheDocument();
  expect(gateway.calls.filter((call) => call.method === "PATCH")).toHaveLength(0);
  expect(gateway.content.sections.editCalls).toHaveLength(0);
});

test("f01_r03_finish_waits_for_unsent_edits", async () => {
  const { gateway, id } = setup({ questions: [makeQuestion(12)] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  gateway.content.sections.editScripts.push({ status: 503, code: "UNAVAILABLE" });
  await user.click(screen.getByRole("button", { name: "Edit answer" }));
  const field = screen.getByLabelText("Answer 1 of question 12");
  await user.clear(field);
  await user.type(field, "changed");
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Wait until your changes are saved")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Finish" })).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(screen.getByRole("button", { name: "Finish" })).toBeEnabled();
  });
  expect(screen.queryByText("Wait until your changes are saved")).not.toBeInTheDocument();
});

test("f01_r03_finish_disabled_when_offline_or_empty", async () => {
  const offline = setup();
  open(offline.gateway, offline.id);
  await screen.findByRole("button", { name: "Finish" });
  const onLine = vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  act(() => {
    window.dispatchEvent(new Event("offline"));
  });
  expect(await screen.findByText("You are offline")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Finish" })).toBeDisabled();
  onLine.mockReturnValue(true);
  act(() => {
    window.dispatchEvent(new Event("online"));
  });
  onLine.mockRestore();
});

test("f01_r03_finish_disabled_when_nothing_was_read", async () => {
  const { gateway, id } = setup({ questions: [] });
  open(gateway, id);
  expect(await screen.findByText(/Nothing was read, so there is nothing to finish/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Finish" })).toBeDisabled();
});

test("f01_r03_double_confirm_sends_once_and_retry_keeps_the_key", async () => {
  const { gateway, id } = setup();
  open(gateway, id);
  const user = userEvent.setup();
  const dialog = await pressFinish(user);
  const endpoint = `POST /api/v1/imports/${id}/complete`;
  gateway.script(endpoint, "network");
  gateway.delayNext(endpoint, 30);
  const confirm = within(dialog).getByRole("button", { name: "Finish the test" });
  await user.dblClick(confirm);
  expect(await screen.findByText("Could not finish. Try again.")).toBeInTheDocument();
  expect(completeCalls(gateway)).toHaveLength(1);
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByText("The test is made.");
  const calls = completeCalls(gateway);
  expect(calls).toHaveLength(2);
  expect(calls[1]?.key).toBe(calls[0]?.key);
});

test("f01_r03_new_key_after_a_definitive_answer", async () => {
  const { gateway, id } = setup();
  open(gateway, id);
  const user = userEvent.setup();
  gateway.content.completeScripts.push({ status: 422, code: "NOT_AVAILABLE" });
  const dialog = await pressFinish(user);
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  await screen.findByText(/This choice is not available yet/);
  await user.click(screen.getByRole("button", { name: "Finish the test" }));
  await screen.findByText("The test is made.");
  const calls = completeCalls(gateway);
  expect(calls).toHaveLength(2);
  expect(calls[1]?.key).not.toBe(calls[0]?.key);
});

test("f01_r03_warnings_not_confirmed_reopens_dialog", async () => {
  const { gateway, id } = setup();
  open(gateway, id);
  const user = userEvent.setup();
  const dialog = await pressFinish(user);
  gateway.content.completeScripts.push({ status: 422, code: "WARNINGS_NOT_CONFIRMED" });
  const sectionReads = () =>
    gateway.calls.filter(
      (call) => call.method === "GET" && call.path.endsWith("/sections/listening"),
    ).length;
  const reads = sectionReads();
  gateway.content.sections.replaceQuestions(id, FLAGGED);
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  expect(await screen.findByText(/Items still to check: 3/)).toBeInTheDocument();
  expect(sectionReads()).toBe(reads + 1);
  expect(screen.getByRole("checkbox", { name: /I understand/ })).not.toBeChecked();
  expect(screen.getByRole("button", { name: "Finish the test" })).toBeDisabled();
});

test("f01_r11_private_is_default_and_contribute_is_locked", async () => {
  const { gateway, id } = setup();
  open(gateway, id);
  const user = userEvent.setup();
  const dialog = await pressFinish(user);
  const priv = within(dialog).getByRole("radio", { name: "Private" });
  const contribute = within(dialog).getByRole("radio", { name: "Contribute to everyone" });
  expect(priv).toBeChecked();
  expect(contribute).toBeDisabled();
  expect(contribute).toHaveAccessibleDescription(
    "Sharing with other learners is not available yet.",
  );
  await user.click(contribute);
  expect(priv).toBeChecked();
  expect(within(dialog).getByText(/writing and recordings always stay private/i)).toBeVisible();
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  await screen.findByText("The test is made.");
  expect((completeCalls(gateway)[0]?.body as { visibility: string }).visibility).toBe("private");
});

test("f01_r11_not_available_answer_goes_back_to_private", async () => {
  const { gateway, id } = setup();
  open(gateway, id);
  const user = userEvent.setup();
  gateway.content.completeScripts.push({
    status: 422,
    code: "VALIDATION_FAILED",
    errors: [{ field: "visibility", code: "NOT_AVAILABLE" }],
  });
  const dialog = await pressFinish(user);
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  expect(await screen.findByText(/This choice is not available yet/)).toBeInTheDocument();
  expect(screen.getByRole("radio", { name: "Private" })).toBeChecked();
});

test("f01_r03_finish_errors_have_texts", async () => {
  const cases: [Parameters<FakeGateway["content"]["completeScripts"]["push"]>[0], string][] = [
    [{ status: 422, code: "COPYRIGHT_BLOCKED" }, "This content cannot be added."],
    [{ status: 409, code: "NOT_READY" }, "The preview is not ready yet."],
    [{ status: 422, code: "SOMETHING_NEW" }, "The test could not be finished."],
    [{ status: 500, code: "INTERNAL" }, "Could not finish. Try again."],
  ];
  for (const [script, text] of cases) {
    const { gateway, id } = setup();
    const view = open(gateway, id);
    const user = userEvent.setup();
    gateway.content.completeScripts.push(script);
    const dialog = await pressFinish(user);
    await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
    expect((await screen.findAllByText(new RegExp(text))).length).toBeGreaterThan(0);
    view.unmount();
  }
});

test("f01_r03_finish_404_shows_not_found", async () => {
  const { gateway, id } = setup();
  open(gateway, id);
  const user = userEvent.setup();
  gateway.content.completeScripts.push({ status: 404, code: "NOT_FOUND" });
  const dialog = await pressFinish(user);
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  expect(await screen.findByRole("button", { name: "Back to Home" })).toBeInTheDocument();
});

test("f01_r03_finished_panel_links_and_book_rest", async () => {
  const first = setup();
  first.gateway.content.completeResult = {
    testIds: ["0192f3c0-0000-7000-8000-0000000000a1", "0192f3c0-0000-7000-8000-0000000000a2"],
    importState: "completed",
  };
  const view = open(first.gateway, first.id);
  const user = userEvent.setup();
  let dialog = await pressFinish(user);
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  const one = await screen.findByRole("link", { name: "Open test 1" });
  expect(one).toHaveAttribute("href", "/library/tests/0192f3c0-0000-7000-8000-0000000000a1");
  expect(screen.getByRole("link", { name: "Open test 2" })).toBeInTheDocument();
  expect(await screen.findByRole("link", { name: "Back to the import list" })).toHaveAttribute(
    "href",
    "/import",
  );
  expect(screen.queryByRole("button", { name: /exam/i })).not.toBeInTheDocument();
  view.unmount();

  const second = setup();
  second.gateway.content.completeResult = {
    testIds: ["0192f3c0-0000-7000-8000-0000000000a3"],
    importState: "preview",
  };
  open(second.gateway, second.id);
  dialog = await pressFinish(user);
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  expect(await screen.findByText(/More tests of this book wait/)).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Go to the import" })).toHaveAttribute(
    "href",
    `/import/${second.id}`,
  );
  expect(screen.getByRole("link", { name: "Open the test" })).toBeInTheDocument();
});

test("f01_r03_user_b_cannot_finish_import_of_a", async () => {
  const { gateway, id } = setup();
  gateway.content.giveTo(id, "0192f3c0-0000-7000-8000-0000000000bb");
  open(gateway, id);
  expect(await screen.findByRole("button", { name: "Back to Home" })).toBeInTheDocument();
  expect(completeCalls(gateway)).toHaveLength(0);
});

const POOR = makeQuestion(12, {
  flags: ["NEEDS_CHECK_EVIDENCE"],
  evidence: { text: "the tour starts", start_ms: 184_200, end_ms: 188_900, align_score: 0.41 },
});
const GOOD = makeQuestion(13, {
  evidence: { text: "near the library", start_ms: 190_000, end_ms: 194_000, align_score: 0.93 },
});
const EDGE = makeQuestion(14, {
  evidence: { text: "at the edge", start_ms: 195_000, end_ms: 198_000, align_score: 0.6 },
});

function cardOf(number: number): HTMLElement {
  const found = document.querySelector<HTMLElement>(`li[data-question="${String(number)}"]`);
  if (found === null) {
    throw new Error(`No card ${String(number)}`);
  }
  return found;
}

test("f01_r27_poor_match_is_shown_not_by_colour_only", async () => {
  const { gateway, id } = setup({ questions: [POOR, GOOD, EDGE] });
  open(gateway, id);
  const user = userEvent.setup();
  await screen.findByText(/Prompt of question 12/);
  expect(within(cardOf(12)).getByText("Poor audio match")).toBeInTheDocument();
  expect(within(cardOf(12)).getByText(/may be wrong/)).toBeInTheDocument();
  expect(within(cardOf(13)).queryByText("Poor audio match")).not.toBeInTheDocument();
  expect(within(cardOf(14)).queryByText("Poor audio match")).not.toBeInTheDocument();
  await user.click(within(cardOf(12)).getByRole("button", { name: /Prompt of question 12/ }));
  const mark = await screen.findByTestId("wave-evidence");
  expect(mark).toHaveClass("review-wave__evidence--poor");
  expect(screen.getByTestId("wave-poor-text")).toHaveTextContent("Poor match");
  expect(mark).not.toContainElement(screen.getByTestId("wave-poor-text"));
  await user.click(within(cardOf(13)).getByRole("button", { name: /Prompt of question 13/ }));
  await waitFor(() => {
    expect(screen.getByTestId("wave-evidence")).not.toHaveClass("review-wave__evidence--poor");
  });
  expect(screen.queryByText("Poor match")).not.toBeInTheDocument();
});

test("f01_r27_poor_match_flag_can_be_marked_checked", async () => {
  const { gateway, id } = setup({
    questions: [POOR],
    warnings: [{ code: "NEEDS_CHECK_EVIDENCE", question: 12 }],
  });
  open(gateway, id);
  const user = userEvent.setup();
  expect(await screen.findByText("Items to check: 1")).toBeInTheDocument();
  await user.click(within(cardOf(12)).getByRole("button", { name: "Mark as checked" }));
  await waitFor(() => {
    expect(gateway.content.sections.editCalls).toHaveLength(1);
  });
  expect((gateway.content.sections.editCalls[0]?.body as { ops: unknown[] }).ops[0]).toMatchObject({
    op: "clear_flag",
    question: 12,
    flag: "NEEDS_CHECK_EVIDENCE",
  });
  expect(await screen.findByText("Nothing left to check")).toBeInTheDocument();
});

test("f01_r14_finish_bar_in_both_tabs_on_phone", async () => {
  setViewport(360);
  const { gateway, id } = setup({ questions: FLAGGED });
  open(gateway, id);
  const user = userEvent.setup();
  const button = await screen.findByRole("button", { name: "Finish" });
  expect(button.closest('[role="tabpanel"]')).toBeNull();
  await user.click(screen.getByRole("tab", { name: "Original page" }));
  const again = screen.getByRole("button", { name: "Finish" });
  await user.click(again);
  expect(await screen.findByRole("dialog")).toBeInTheDocument();
});

test("f01_r03_finish_screen_a11y_and_i18n", async () => {
  for (const language of ["en", "vi"] as const) {
    const text = i18n.getFixedT(language, "import-review");
    const gateway = new FakeGateway({ signedIn: true });
    gateway.me = { ...gateway.me, locale: language };
    const { id } = setup({ questions: FLAGGED }, gateway);
    const view = open(gateway, id, language);
    const user = userEvent.setup();
    const finishName = text("finish.button");
    const button = await screen.findByRole("button", { name: finishName });
    await user.click(button);
    const dialog = await screen.findByRole("dialog");
    expect(await violationsIn(dialog)).toEqual([]);
    expect(within(dialog).getByText(text("finish.private"))).toBeVisible();
    await user.click(within(dialog).getByRole("button", { name: text("finish.cancel") }));
    await waitFor(() => {
      expect(button).toHaveFocus();
    });
    await user.click(button);
    const reopened = await screen.findByRole("dialog");
    await user.click(within(reopened).getByRole("checkbox"));
    await user.click(within(reopened).getByRole("button", { name: text("finish.confirm") }));
    await screen.findByText(text("finished.made"));
    expect(await violationsIn(view.container)).toEqual([]);
    view.unmount();
  }
});

test("f01_r03_no_url_or_body_logged", async () => {
  const spies = (["log", "debug", "info", "warn", "error"] as const).map((name) =>
    vi.spyOn(console, name).mockImplementation(() => undefined),
  );
  const { gateway, id } = setup({ questions: FLAGGED });
  open(gateway, id);
  const user = userEvent.setup();
  const dialog = await pressFinish(user);
  await user.click(within(dialog).getByRole("checkbox"));
  await user.click(within(dialog).getByRole("button", { name: "Finish the test" }));
  await screen.findByText("The test is made.");
  for (const spy of spies) {
    expect(spy).not.toHaveBeenCalled();
  }
});
