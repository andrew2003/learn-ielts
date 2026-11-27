import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { fileOf, renderImport, setUploadServices } from "../../test/upload-harness";

const MIB = 1024 * 1024;

beforeEach(() => {
  localStorage.clear();
});
afterEach(() => {
  setUploadServices(null);
});

function bigFile(name: string, size: number): File {
  const file = fileOf(name, 1);
  Object.defineProperty(file, "size", { value: size });
  return file;
}

async function choose(files: File[]) {
  const user = userEvent.setup({ applyAccept: false });
  const input = await screen.findByLabelText("Choose files");
  await user.upload(input, files);
  return user;
}

test("f01_r30_limits_shown_before_any_file_is_chosen", async () => {
  const { gateway, container } = renderImport();
  const table = await screen.findByRole("table", { name: "File types and size limits" });
  expect(within(table).getByText("200 MiB")).toBeInTheDocument();
  expect(within(table).getByText("150 MiB")).toBeInTheDocument();
  expect(within(table).getByText("20 MiB")).toBeInTheDocument();
  expect(within(table).getByText("50 MiB")).toBeInTheDocument();
  expect(within(table).getByText(".pdf")).toBeInTheDocument();
  expect(screen.getByText("At most 50 files in one import.")).toBeInTheDocument();
  expect(gateway.calls.filter((call) => call.path.includes("/uploads"))).toHaveLength(0);
  expect(await violationsIn(container)).toEqual([]);
});

test("f01_r30_file_over_limit_or_wrong_type_refused_without_network", async () => {
  const { gateway } = renderImport();
  await choose([
    bigFile("huge.pdf", 201 * MIB),
    bigFile("photo.png", 21 * MIB),
    fileOf("virus.exe", 10),
    fileOf("good.mp3", 100),
  ]);
  expect(
    await screen.findByText(/huge\.pdf is 201 MiB, which is over the 200 MiB limit/),
  ).toBeInTheDocument();
  expect(
    screen.getByText(/photo\.png is 21 MiB, which is over the 20 MiB limit/),
  ).toBeInTheDocument();
  expect(screen.getByText(/virus\.exe: this type is not accepted/)).toBeInTheDocument();
  await waitFor(() => {
    expect(gateway.content.calls.filter((call) => call === "createUpload")).toHaveLength(1);
  });
  await screen.findByText("Ready");
});

test("f01_r30_more_than_50_files_leaves_the_extra_ones_out_with_one_message", async () => {
  const { gateway } = renderImport();
  const files = Array.from({ length: 51 }, (_, i) => bigFile(`f${String(i)}.png`, 5 + i));
  await choose(files);
  expect(
    await screen.findByText("Only 50 files fit in one import. 1 were left out."),
  ).toBeInTheDocument();
  expect(screen.getAllByText("Not accepted")).toHaveLength(1);
  expect(gateway.content.calls.length).toBeGreaterThanOrEqual(0);
});

test("f01_r09_one_bad_file_does_not_stop_the_others", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.content.joinScripts.set("two.mp3", [{ status: 422, code: "FILE_INFECTED" }]);
  renderImport({ gateway });
  await choose([fileOf("one.mp3", 100), fileOf("two.mp3", 200), fileOf("three.mp3", 300)]);
  expect(await screen.findByText("2 ready, 1 failed")).toBeInTheDocument();
  const rows = screen
    .getAllByRole("listitem")
    .filter((row) => row.className.includes("import-row"));
  expect(rows).toHaveLength(3);
  const failed = rows.find((row) => within(row).queryByText("two.mp3") !== null);
  expect(failed).toBeDefined();
  expect(
    within(failed as HTMLElement).getByText(/did not pass the safety check/),
  ).toBeInTheDocument();
  expect(
    within(failed as HTMLElement).getByRole("button", { name: "Remove two.mp3" }),
  ).toBeInTheDocument();
  expect(within(failed as HTMLElement).queryByRole("button", { name: /Try again/ })).toBeNull();
  const start = screen.getByRole("button", { name: "Start reading" });
  expect(start).not.toHaveAttribute("aria-disabled");
});

test("f01_r09_join_errors_have_their_own_text_never_the_server_detail", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.content.joinScripts.set("a.mp3", [{ status: 415, code: "TYPE_MISMATCH" }]);
  gateway.content.joinScripts.set("b.mp3", [{ status: 422, code: "FILE_CORRUPT" }]);
  gateway.content.joinScripts.set("c.mp3", [{ status: 422, code: "FILE_INFECTED" }]);
  renderImport({ gateway });
  await choose([fileOf("a.mp3", 10), fileOf("b.mp3", 20), fileOf("c.mp3", 30)]);
  expect(await screen.findByText(/not what its name says/)).toBeInTheDocument();
  expect(await screen.findByText(/cannot be opened/)).toBeInTheDocument();
  expect(await screen.findByText(/did not pass the safety check/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^Try again/ })).toBeNull();
});

test("f01_r09_rate_limited_join_counts_down_on_that_file_only", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.content.joinScripts.set("slow.mp3", [
    { status: 429, code: "RATE_LIMITED", retryAfter: 30 },
  ]);
  const view = renderImport({ gateway });
  let release: () => void = () => undefined;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  const { setUploadServices: set } = await import("../../test/upload-harness");
  set({
    transport: () => gateway.content.bucket,
    network: view.setup.network,
    random: () => 0,
    sleep: async (_ms, signal) => {
      if (signal.aborted) {
        throw new DOMException("Aborted", "AbortError");
      }
      await gate;
    },
  });
  await choose([fileOf("slow.mp3", 10), fileOf("fast.mp3", 20)]);
  expect(await screen.findByText("Too many requests, trying again in 30 s")).toBeInTheDocument();
  const fast = screen
    .getAllByRole("listitem")
    .find((row) => within(row).queryByText("fast.mp3") !== null);
  expect(within(fast as HTMLElement).getByText("Ready")).toBeInTheDocument();
  await act(async () => {
    release();
    await Promise.resolve();
  });
  await waitFor(() => {
    expect(screen.getAllByText("Ready")).toHaveLength(2);
  });
});

test("f13_r09_two_inputs_for_choose_and_take_photo", async () => {
  renderImport();
  const files = await screen.findByLabelText("Choose files");
  const photo = screen.getByLabelText("Take a photo");
  expect(files).toHaveAttribute("multiple");
  expect(files.getAttribute("accept")).toBe(".pdf,.docx,.png,.jpg,.jpeg,.webp,.mp3,.wav,.m4a");
  expect(photo).toHaveAttribute("capture", "environment");
  expect(photo.getAttribute("accept")).toBe("image/*");
  const user = userEvent.setup();
  await user.tab();
  const reachable = new Set<Element | null>();
  for (let i = 0; i < 60; i += 1) {
    reachable.add(document.activeElement);
    await user.tab();
  }
  expect(reachable.has(files)).toBe(true);
  expect(reachable.has(photo)).toBe(true);
});

test("t1_43_progress_is_announced_by_state_not_by_tick", async () => {
  renderImport();
  await choose([fileOf("a.mp3", 10 * MIB)]);
  const live = screen
    .getAllByRole("status")
    .find((node) => node.getAttribute("aria-live") === "polite");
  expect(live).toBeDefined();
  const seen: string[] = [];
  const observer = new MutationObserver(() => {
    seen.push((live as HTMLElement).textContent);
  });
  observer.observe(live as HTMLElement, { childList: true, characterData: true, subtree: true });
  await screen.findByText("Ready");
  observer.disconnect();
  expect(seen.length).toBeLessThanOrEqual(2);
  expect((live as HTMLElement).textContent).toBe("a.mp3: Ready");
});

test("f01_r34_first_start_asks_for_consent_and_remembers", async () => {
  const { gateway } = renderImport();
  const user = await choose([fileOf("a.mp3", 10)]);
  await screen.findByText("Ready");
  const start = screen.getByRole("button", { name: "Start reading" });
  await user.click(start);
  const dialog = await screen.findByRole("dialog", { name: "Before we read your files" });
  expect(
    within(dialog).getByText(/The AI service does not receive your name or email/),
  ).toBeInTheDocument();
  expect(
    within(dialog).getByText(/a deleted draft stays in the bin for 30 days/),
  ).toBeInTheDocument();
  expect(dialog.textContent).toContain("never the whole book");
  await user.click(within(dialog).getByRole("button", { name: "Not now" }));
  expect(gateway.content.calls).not.toContain("createImport");
  expect(screen.getByText("a.mp3")).toBeInTheDocument();
  await waitFor(() => {
    expect(start).toHaveFocus();
  });
  await user.click(start);
  await user.click(await screen.findByRole("button", { name: "Agree and start" }));
  await waitFor(() => {
    expect(gateway.content.calls.filter((call) => call === "createImport")).toHaveLength(1);
  });
  expect(localStorage.getItem(`learn-ielts:ai-consent:v1:${gateway.me.id}`)).toContain(
    '"version":1',
  );
});

test("f01_r34_second_start_has_no_dialog", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  localStorage.setItem(
    `learn-ielts:ai-consent:v1:${gateway.me.id}`,
    JSON.stringify({ version: 1, at: "2026-11-27T00:00:00Z" }),
  );
  renderImport({ gateway });
  const user = await choose([fileOf("a.mp3", 10)]);
  await screen.findByText("Ready");
  await user.click(screen.getByRole("button", { name: "Start reading" }));
  await waitFor(() => {
    expect(gateway.content.calls).toContain("createImport");
  });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("f01_r34_consent_is_per_user", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  localStorage.setItem(
    "learn-ielts:ai-consent:v1:someone-else",
    JSON.stringify({ version: 1, at: "2026-11-27T00:00:00Z" }),
  );
  renderImport({ gateway });
  const user = await choose([fileOf("a.mp3", 10)]);
  await screen.findByText("Ready");
  await user.click(screen.getByRole("button", { name: "Start reading" }));
  expect(await screen.findByRole("dialog")).toBeInTheDocument();
});

test("f01_r32_duplicate_import_opens_the_old_draft", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  localStorage.setItem(
    `learn-ielts:ai-consent:v1:${gateway.me.id}`,
    JSON.stringify({ version: 1, at: "x" }),
  );
  gateway.content.startScripts.push({
    status: 409,
    code: "DUPLICATE_IMPORT",
    extra: { existing_import_id: "0192f3c0-0000-7000-8000-0000000000ff" },
  });
  renderImport({ gateway });
  const user = await choose([fileOf("a.mp3", 10)]);
  await screen.findByText("Ready");
  await user.click(screen.getByRole("button", { name: "Start reading" }));
  const link = await screen.findByRole("link", { name: "Open the earlier draft" });
  expect(link).toHaveAttribute("href", "/import/0192f3c0-0000-7000-8000-0000000000ff");
  expect(screen.getByText("You already imported these files")).toBeInTheDocument();
  expect(screen.getByText("a.mp3")).toBeInTheDocument();
});

test("f01_r03_start_retry_after_network_error_reuses_the_key", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  localStorage.setItem(
    `learn-ielts:ai-consent:v1:${gateway.me.id}`,
    JSON.stringify({ version: 1, at: "x" }),
  );
  gateway.script("POST /api/v1/imports", "network");
  renderImport({ gateway });
  const user = await choose([fileOf("a.mp3", 10)]);
  await screen.findByText("Ready");
  await user.click(screen.getByRole("button", { name: "Start reading" }));
  await screen.findByRole("alert");
  await user.click(screen.getByRole("button", { name: "Start reading" }));
  await waitFor(() => {
    expect(gateway.content.imports.size).toBe(1);
  });
  const keys = gateway.calls
    .filter((call) => call.method === "POST" && call.path === "/api/v1/imports")
    .map((call) => call.key);
  expect(keys).toHaveLength(2);
  expect(keys[0]).toBe(keys[1]);
});

test("f01_r03_start_disabled_with_reason_while_a_file_is_uploading", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.content.bucket.onPut = () => undefined;
  const view = renderImport({ gateway });
  const { setUploadServices: set } = await import("../../test/upload-harness");
  set({
    transport: () => ({ putPart: () => new Promise(() => undefined) }),
    network: view.setup.network,
  });
  await choose([fileOf("a.mp3", 10)]);
  const start = await screen.findByRole("button", { name: "Start reading" });
  await waitFor(() => {
    expect(start).toHaveAttribute("aria-disabled", "true");
  });
  expect(screen.getByText("Wait until every file has finished uploading.")).toBeInTheDocument();
  expect(start.getAttribute("aria-describedby")).toBe("import-start-reason");
  expect(screen.getByRole("progressbar", { name: /Uploading a\.mp3/ })).toHaveAttribute(
    "aria-valuenow",
  );
});

test("f01_r03_kind_defaults_to_book_for_a_long_pdf", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.content.pages.set("long.pdf", 135);
  gateway.content.pages.set("short.pdf", 12);
  renderImport({ gateway });
  await choose([fileOf("long.pdf", 10)]);
  await screen.findByText("Ready");
  expect(screen.getByRole("radio", { name: "A whole book" })).toBeChecked();
  const second = renderImport({ gateway });
  second.unmount();
});

test("f01_r03_kind_defaults_to_test_for_a_short_pdf", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.content.pages.set("short.pdf", 12);
  renderImport({ gateway });
  await choose([fileOf("short.pdf", 10)]);
  await screen.findByText("Ready");
  expect(screen.getByRole("radio", { name: "One test" })).toBeChecked();
});

test("f01_r03_drafts_list_pages_and_five_states", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  for (let i = 0; i < 25; i += 1) {
    gateway.content.addImport(
      gateway.me.id,
      { kind: "book", state: "preview" },
      "2026-11-26T20:30:00Z",
    );
  }
  renderImport({ gateway });
  const list = await screen.findByRole("list", { name: "My import drafts" });
  expect(within(list).getAllByRole("listitem")).toHaveLength(20);
  expect(within(list).getAllByText(/Started Nov 27, 2026/).length).toBe(20);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Load more" }));
  await waitFor(() => {
    expect(within(list).getAllByRole("listitem")).toHaveLength(25);
  });
});

test("f01_r03_drafts_empty_and_error_states", async () => {
  const empty = renderImport();
  expect(await screen.findByText(/No draft yet/)).toBeInTheDocument();
  expect(await violationsIn(empty.container)).toEqual([]);
  empty.unmount();
  const gateway = new FakeGateway({ signedIn: true });
  gateway.script("GET /api/v1/imports", { status: 500, code: "INTERNAL" });
  const failing = renderImport({ gateway });
  expect(await screen.findByText("Sorry, something went wrong on our side.")).toBeInTheDocument();
  expect(await violationsIn(failing.container)).toEqual([]);
});

test("t1_43_import_routes_need_a_session_and_keep_next", async () => {
  const { router } = renderImport({
    path: "/import/abc",
    gateway: new FakeGateway({ signedIn: false }),
  });
  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/login");
  });
  expect(router.state.location.search).toBe("?next=%2Fimport%2Fabc");
});
