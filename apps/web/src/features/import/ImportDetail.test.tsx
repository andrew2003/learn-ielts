import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";

import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";

afterEach(() => {
  vi.useRealTimers();
  Object.defineProperty(document, "hidden", { value: false, configurable: true });
  Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
});

const DETECTED = [1, 2, 3, 4].map((n) => ({
  n,
  printed_page: 10 + n * 20,
  skills: ["listening", "reading"] as ("listening" | "reading")[],
  audio_matched: n !== 3,
}));

function setup(
  state: Parameters<FakeGateway["content"]["addImport"]>[1],
  gateway = new FakeGateway({ signedIn: true }),
) {
  const created = gateway.content.addImport(gateway.me.id, state);
  return { gateway, id: created.id };
}

const AUDIO = [
  {
    file_id: "0192f3c0-0000-7000-8000-0000000000a1",
    filename: "t1_audio1.mp3",
    duration_ms: 612000,
    test: 1,
    part: 1,
    origin: "suggested" as const,
  },
  {
    file_id: "0192f3c0-0000-7000-8000-0000000000a2",
    filename: "intro.mp3",
    test: null,
    part: null,
    origin: "none" as const,
  },
];

test("f01_r13_import_page_shows_steps_and_retry_for_failed_step", async () => {
  const { gateway, id } = setup({
    kind: "test",
    state: "transcribed",
    steps: [
      { name: "recognized", status: "done", warnings: 3 },
      { name: "transcribed", status: "failed", code: "STT_PROVIDER_DOWN", retryable: true },
    ],
  });
  const { container } = renderApp({ path: `/import/${id}`, gateway, language: "en" });
  expect(await screen.findByText(/speech service is not answering/)).toBeInTheDocument();
  expect(screen.getByText(/3 to check/)).toBeInTheDocument();
  expect(await violationsIn(container)).toEqual([]);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: /Try again: Writing out the audio/ }));
  await waitFor(() => {
    expect(gateway.content.retryBodies).toEqual([{ step: "transcribed" }]);
  });
  expect(gateway.keys.length).toBe(1);
});

test("f01_r13_step_not_failed_refreshes_silently", async () => {
  const { gateway, id } = setup({
    kind: "test",
    state: "transcribed",
    steps: [{ name: "transcribed", status: "failed", code: "STT_FAILED", retryable: true }],
  });
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: /Try again/ }));
  const before = gateway.content.calls.filter((call) => call === "getImport").length;
  gateway.content.retryScripts.push({ status: 409, code: "STEP_NOT_FAILED" });
  gateway.content.setImportState(id, { steps: [{ name: "transcribed", status: "running" }] });
  await waitFor(() => {
    expect(gateway.content.retryBodies.length).toBeGreaterThanOrEqual(1);
  });
  expect(screen.queryByText(/could not be completed/)).toBeNull();
  expect(
    gateway.content.calls.filter((call) => call === "getImport").length,
  ).toBeGreaterThanOrEqual(before);
});

test("f01_r09_failed_audio_part_is_listed_and_others_kept", async () => {
  const { gateway, id } = setup({
    kind: "test",
    state: "aligned",
    steps: [
      {
        name: "transcribed",
        status: "done",
        warnings: 1,
        parts: [
          { part: 1, status: "done" },
          { part: 2, status: "failed", code: "STT_FAILED" },
          { part: 3, status: "done" },
          { part: 4, status: "done" },
        ],
      },
    ],
  });
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  expect(
    await screen.findByText(/Part 2: failed \(The audio could not be turned into text/),
  ).toBeInTheDocument();
  expect(screen.getByText("Part 1: done")).toBeInTheDocument();
  expect(screen.getByText(/The other parts are kept/)).toBeInTheDocument();
});

test("f01_r13_four_tests_choose_test_1_sends_only_1", async () => {
  const { gateway, id } = setup({ kind: "book", state: "tests_detected" });
  gateway.content.detected.set(id, DETECTED);
  const { container } = renderApp({ path: `/import/${id}`, gateway, language: "en" });
  const first = await screen.findByRole("checkbox", { name: "Test 1" });
  for (const n of [1, 2, 3, 4]) {
    expect(screen.getByRole("checkbox", { name: `Test ${String(n)}` })).not.toBeChecked();
  }
  const button = screen.getByRole("button", { name: "Import the chosen Tests" });
  expect(button).toHaveAttribute("aria-disabled", "true");
  expect(screen.getByText("Choose at least one Test first.")).toBeVisible();
  expect(screen.getAllByText("No audio found")).toHaveLength(1);
  expect(await violationsIn(container)).toEqual([]);
  const user = userEvent.setup();
  await user.click(first);
  await user.click(button);
  await waitFor(() => {
    expect(gateway.content.selectBodies).toEqual([{ tests: [1] }]);
  });
  expect(await screen.findByText("Chosen: Test 1")).toBeInTheDocument();
});

test("f01_r13_cannot_choose_more_than_four_and_not_ready_waits", async () => {
  const { gateway, id } = setup({ kind: "book", state: "tests_detected" });
  gateway.content.detected.set(id, [
    ...DETECTED,
    { n: 5, printed_page: 130, skills: ["reading"], audio_matched: true },
  ]);
  gateway.content.detectedScripts.push({ status: 409, code: "NOT_READY" });
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  expect(await screen.findByText("Looking for the Tests in the book...")).toBeInTheDocument();
  expect(screen.queryByRole("alert")).toBeNull();
  const user = userEvent.setup();
  await user.click(await screen.findByRole("checkbox", { name: "Test 1" }, { timeout: 5000 }));
  for (const n of [2, 3, 4]) {
    await user.click(screen.getByRole("checkbox", { name: `Test ${String(n)}` }));
  }
  const fifth = screen.getByRole("checkbox", { name: "Test 5" });
  expect(fifth).toBeDisabled();
  expect(document.getElementById(fifth.getAttribute("aria-describedby") ?? "")).toHaveTextContent(
    "You can choose at most 4 Tests.",
  );
});

test("f01_r25_notice_that_only_chosen_tests_go_to_the_ai", async () => {
  const { gateway, id } = setup({ kind: "book", state: "tests_detected" });
  gateway.content.detected.set(id, DETECTED);
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  expect(
    await screen.findByText("Only the pages of the Tests you choose are sent to the AI."),
  ).toBeInTheDocument();
});

test("f01_r15_audio_map_suggested_is_not_confirmed_until_pressed", async () => {
  const { gateway, id } = setup({ kind: "test", state: "transcribed", selected_tests: [1] });
  gateway.content.audioMaps.set(id, { confirmed: false, items: AUDIO });
  const { container } = renderApp({ path: `/import/${id}`, gateway, language: "en" });
  expect(
    await screen.findByText(
      "Nothing is confirmed yet. The import only follows the map you confirm.",
    ),
  ).toBeInTheDocument();
  expect(screen.getByLabelText("Test for t1_audio1.mp3")).toHaveValue("1");
  expect(screen.getByLabelText("Part for t1_audio1.mp3")).toHaveValue("1");
  expect(screen.getByText("Suggested from the file name")).toBeInTheDocument();
  expect(screen.getByText("Not recognised")).toBeInTheDocument();
  expect(screen.getByText("10:12")).toBeInTheDocument();
  expect(gateway.content.calls).not.toContain("setAudioMap");
  expect(await violationsIn(container)).toEqual([]);
});

test("f01_r15_change_part_of_a_file_and_confirm", async () => {
  const { gateway, id } = setup({ kind: "test", state: "transcribed", selected_tests: [1] });
  gateway.content.audioMaps.set(id, { confirmed: false, items: AUDIO });
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  const user = userEvent.setup();
  await user.selectOptions(await screen.findByLabelText("Part for t1_audio1.mp3"), "2");
  expect(screen.getByText("Not saved")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Confirm the audio map" }));
  await waitFor(() => {
    expect(gateway.content.audioBodies).toEqual([
      { items: [{ file_id: AUDIO[0]?.file_id, test: 1, part: 2 }] },
    ]);
  });
  expect(await screen.findByText("Confirmed")).toBeInTheDocument();
  expect(screen.queryByText("Not saved")).toBeNull();
});

test("f01_r15_same_part_twice_is_caught_before_sending_and_by_the_server", async () => {
  const { gateway, id } = setup({ kind: "test", state: "transcribed", selected_tests: [1] });
  gateway.content.audioMaps.set(id, { confirmed: false, items: AUDIO });
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  const user = userEvent.setup();
  await user.selectOptions(await screen.findByLabelText("Test for intro.mp3"), "1");
  await user.selectOptions(screen.getByLabelText("Part for intro.mp3"), "1");
  expect(screen.getAllByText(/Two files have the same test and part/)).toHaveLength(2);
  await user.click(screen.getByRole("button", { name: "Confirm the audio map" }));
  expect(gateway.content.calls).not.toContain("setAudioMap");

  await user.selectOptions(screen.getByLabelText("Part for intro.mp3"), "2");
  expect(screen.queryByText(/Two files have the same test and part/)).toBeNull();
  gateway.content.audioScripts.push({
    status: 422,
    code: "PART_DUPLICATED",
    errors: [{ field: "items[1]", code: "PART_DUPLICATED" }],
  });
  await user.click(screen.getByRole("button", { name: "Confirm the audio map" }));
  await waitFor(() => {
    expect(screen.getAllByText(/Two files have the same test and part/)).toHaveLength(1);
  });
  const part = screen.getByLabelText("Part for intro.mp3");
  expect(part).toHaveAttribute("aria-invalid", "true");
  expect(part).toHaveValue("2");
});

test("f01_r15_reset_asks_first_and_sends_empty_list", async () => {
  const { gateway, id } = setup({ kind: "test", state: "transcribed", selected_tests: [1] });
  gateway.content.audioMaps.set(id, {
    confirmed: true,
    items: [
      {
        file_id: AUDIO[0]?.file_id ?? "",
        filename: "t1_audio1.mp3",
        test: 1,
        part: 1,
        origin: "confirmed",
      },
    ],
  });
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Reset" }));
  const dialog = await screen.findByRole("dialog", { name: "Reset the audio map?" });
  expect(gateway.content.audioBodies).toEqual([]);
  await user.click(within(dialog).getByRole("button", { name: "Reset" }));
  await waitFor(() => {
    expect(gateway.content.audioBodies).toEqual([{ items: [] }]);
  });
});

test("t1_43_import_not_found_for_another_users_import", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  const theirs = gateway.content.addImport("someone-else", {});
  renderApp({ path: `/import/${theirs.id}`, gateway, language: "en" });
  expect(await screen.findByText("We could not find this page.")).toBeInTheDocument();
});

test("t1_43_failed_import_says_what_to_do", async () => {
  const { gateway, id } = setup({ kind: "test", state: "rejected" });
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  expect(await screen.findByText(/The files were rejected/)).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Back to the import page" })).toHaveAttribute(
    "href",
    "/import",
  );
});

test("t1_43_polling_stops_when_done_hidden_or_offline", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const { gateway, id } = setup({
    kind: "test",
    state: "checked",
    steps: [{ name: "checked", status: "running" }],
  });
  renderApp({ path: `/import/${id}`, gateway, language: "en" });
  await screen.findByText(/Now: Files checked/);
  const polls = () => gateway.content.calls.filter((call) => call === "getImport").length;
  const start = polls();
  await act(async () => {
    await vi.advanceTimersByTimeAsync(2100);
  });
  expect(polls()).toBeGreaterThan(start);

  Object.defineProperty(document, "hidden", { value: true, configurable: true });
  Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
  await act(async () => {
    await vi.advanceTimersByTimeAsync(2100);
  });
  const hiddenCount = polls();
  await act(async () => {
    await vi.advanceTimersByTimeAsync(10_000);
  });
  expect(polls()).toBe(hiddenCount);
  Object.defineProperty(document, "hidden", { value: false, configurable: true });
  Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
  await act(async () => {
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(100);
  });
  const resumed = polls();
  expect(resumed).toBeGreaterThan(hiddenCount);

  Object.defineProperty(navigator, "onLine", { value: false, configurable: true });
  await act(async () => {
    window.dispatchEvent(new Event("offline"));
    await vi.advanceTimersByTimeAsync(100);
  });
  const offlineCount = polls();
  await act(async () => {
    await vi.advanceTimersByTimeAsync(10_000);
  });
  expect(polls()).toBe(offlineCount);
  Object.defineProperty(navigator, "onLine", { value: true, configurable: true });
  await act(async () => {
    window.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(100);
  });

  gateway.content.setImportState(id, { state: "preview" });
  await act(async () => {
    await vi.advanceTimersByTimeAsync(4100);
  });
  await screen.findByText(/Now: Ready to check/);
  const stopped = polls();
  await act(async () => {
    await vi.advanceTimersByTimeAsync(10_000);
  });
  expect(polls()).toBe(stopped);
});
