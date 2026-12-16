import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../../test/a11y";
import { drillGateway, sectionUuid } from "../../../test/drill-fixtures";
import { FakeGateway } from "../../../test/fake-gateway";
import { renderApp } from "../../../test/render-app";
import { setViewport } from "../../../test/viewport";
import { i18n } from "../../../i18n/setup";

const en = i18n.getFixedT("en", "listening");
const enApp = i18n.getFixedT("en", "app");
const enLib = i18n.getFixedT("en", "library");

function lesson(n: number, audio: "ready" | "missing" = "ready") {
  const id = (kind: string) => `0192f2a0-0000-7000-8000-000000000${kind}0${String(n)}`;
  return {
    test_id: id("c"),
    section_id: id("d"),
    version_id: id("e"),
    title: `Booking a room ${String(n)}`,
    source: "ai_made" as const,
    level: 2,
    topic: "education",
    accent: "british",
    audio,
    created_at: "2026-12-14T09:30:00Z",
  };
}

const card = () => screen.findByRole("region", { name: en("suggested.title") });
const open = (gateway: FakeGateway, theme?: "dark") =>
  renderApp({
    gateway,
    path: "/listening/learn",
    language: "en",
    ...(theme === undefined ? {} : { theme }),
  });
const signedIn = () => new FakeGateway({ signedIn: true });
const calls = (gateway: FakeGateway) => gateway.count("GET /api/v1/listening/suggested");

afterEach(() => {
  // The query library stays offline until it hears otherwise, and only listens while mounted.
  window.dispatchEvent(new Event("online"));
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("suggested card", () => {
  test("f03_r04_suggested_card_lists_ai_lessons_with_their_label", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.learning.suggestedAnswers = [
      { level: 2, items: [lesson(1), lesson(2, "missing")], composing: false },
    ];
    const view = open(gateway);
    const region = await card();
    const items = await within(region).findAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(within(region).getByText(en("suggested.level", { level: 2 }))).toBeInTheDocument();
    for (const item of items) {
      expect(within(item).getByText(enLib("source.ai_made"))).toBeInTheDocument();
      expect(within(item).getByText(en("drill.accent.british"))).toBeInTheDocument();
      expect(within(item).getByText(en("practice.topic.education"))).toBeInTheDocument();
    }
    const missing = items[1] as HTMLElement;
    expect(within(missing).getByText(en("suggested.noAudio"))).toBeInTheDocument();
    expect(within(missing).queryByRole("button")).toBeNull();
    await user.click(
      within(items[0] as HTMLElement).getByRole("button", { name: enLib("sections.practice") }),
    );
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: enLib("practiceStart.confirm") }));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toMatch(/^\/practice\//);
    });
    const created = gateway.calls.find((c) => `${c.method} ${c.path}` === "POST /api/v1/attempts");
    expect(created?.body).toMatchObject({
      mode: "practice",
      target: { type: "section", id: lesson(1).section_id },
    });
  });

  test("f03_r04_composing_is_announced_and_never_empty", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = drillGateway([{ texts: [] }]);
    gateway.learning.suggestedAnswers = [{ level: 1, items: [], composing: true }];
    open(gateway);
    const region = await card();
    expect(await within(region).findByText(en("suggested.composing"))).toBeInTheDocument();
    expect(
      within(region).getByText(en("suggested.meanwhile", { title: "Section 1" })),
    ).toBeInTheDocument();
    expect(await violationsIn(document.body)).toEqual([]);
    const links = within(region).getAllByRole("link");
    expect(links.map((link) => link.getAttribute("href"))).toEqual([
      `/listening/sections/${sectionUuid(1)}`,
      `/listening/sections/${sectionUuid(1)}/dictation`,
      `/listening/sections/${sectionUuid(1)}/shadowing`,
    ]);
    const first = calls(gateway);
    await act(() => vi.advanceTimersByTimeAsync(15_000));
    expect(calls(gateway)).toBe(first + 1);
    gateway.learning.suggestedAnswers = [{ level: 1, items: [lesson(1)], composing: false }];
    await act(() => vi.advanceTimersByTimeAsync(15_000));
    expect(
      await within(region).findByText(en("suggested.arrived", { title: lesson(1).title })),
    ).toBeInTheDocument();
    const done = calls(gateway);
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(calls(gateway)).toBe(done);
  });

  test("f03_r04_composing_gives_up_after_forty_repeats_and_can_retry", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTime(ms) });
    const gateway = signedIn();
    gateway.learning.suggestedAnswers = [{ level: 1, items: [], composing: true }];
    open(gateway);
    const region = await card();
    await within(region).findByText(en("suggested.composing"));
    for (let at = 0; at < 45; at += 1) {
      await act(() => vi.advanceTimersByTimeAsync(15_000));
    }
    expect(calls(gateway)).toBe(41);
    expect(within(region).getByText(en("suggested.late"))).toBeInTheDocument();
    await user.click(within(region).getByRole("button", { name: en("suggested.retry") }));
    await within(region).findByText(en("suggested.composing"));
    expect(calls(gateway)).toBe(42);
    expect(within(region).getByRole("heading", { name: en("suggested.title") })).toHaveFocus();
  });

  test("f03_r04_one_failed_repeat_does_not_stop_the_waiting", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = signedIn();
    gateway.learning.suggestedAnswers = [{ level: 1, items: [], composing: true }];
    open(gateway);
    const region = await card();
    await within(region).findByText(en("suggested.composing"));
    gateway.learning.fail("getListeningSuggested", { status: 503, code: "UNAVAILABLE" });
    await act(() => vi.advanceTimersByTimeAsync(15_000));
    expect(within(region).getByText(en("suggested.unavailable"))).toBeInTheDocument();
    gateway.learning.suggestedAnswers = [{ level: 1, items: [lesson(1)], composing: false }];
    await act(() => vi.advanceTimersByTimeAsync(15_000));
    expect(
      await within(region).findByText(en("suggested.arrived", { title: lesson(1).title })),
    ).toBeInTheDocument();
    expect(within(region).queryByText(en("suggested.unavailable"))).toBeNull();
  });

  test("f03_r04_repeats_that_keep_failing_stop_at_the_same_bound", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = signedIn();
    gateway.learning.suggestedAnswers = [{ level: 1, items: [], composing: true }];
    open(gateway);
    const region = await card();
    await within(region).findByText(en("suggested.composing"));
    const failure = { status: 503, code: "UNAVAILABLE" };
    gateway.learning.fail("getListeningSuggested", ...Array.from({ length: 60 }, () => failure));
    for (let at = 0; at < 45; at += 1) {
      await act(() => vi.advanceTimersByTimeAsync(15_000));
    }
    expect(calls(gateway)).toBe(41);
    expect(within(region).getByText(en("suggested.late"))).toBeInTheDocument();
    expect(within(region).queryByText(en("suggested.composing"))).toBeNull();
  });

  test("f03_r04_empty_error_and_offline_say_what_to_do", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    const view = open(gateway);
    let region = await card();
    expect(await within(region).findByText(en("suggested.none"))).toBeInTheDocument();
    const before = calls(gateway);
    await user.click(within(region).getByRole("button", { name: en("suggested.retry") }));
    await waitFor(() => {
      expect(calls(gateway)).toBe(before + 1);
    });
    expect(await violationsIn(view.container)).toEqual([]);
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    window.dispatchEvent(new Event("offline"));
    expect(await within(region).findByText(en("suggested.offline"))).toBeInTheDocument();
    vi.restoreAllMocks();
    window.dispatchEvent(new Event("online"));
    cleanup();

    const down = signedIn();
    down.learning.fail("getListeningSuggested", { status: 503, code: "UNAVAILABLE" });
    const failed = open(down, "dark");
    region = await card();
    expect(await within(region).findByText(en("suggested.unavailable"))).toBeInTheDocument();
    expect(await violationsIn(failed.container)).toEqual([]);
    await user.click(within(region).getByRole("button", { name: enApp("states.retry") }));
    expect(await within(region).findByText(en("suggested.none"))).toBeInTheDocument();
  });

  test("f13_r08_suggested_card_loading_and_system_error_at_360px", async () => {
    setViewport(360);
    const slow = signedIn();
    slow.delayNext("GET /api/v1/listening/suggested", 400);
    open(slow);
    expect(await within(await card()).findByText(en("suggested.loading"))).toBeInTheDocument();
    cleanup();
    const broken = signedIn();
    broken.learning.fail("getListeningSuggested", { status: 500, code: "INTERNAL" });
    const view = open(broken);
    expect(await within(await card()).findByText(enApp("states.systemTitle"))).toBeInTheDocument();
    expect(await violationsIn(view.container)).toEqual([]);
  });

  test("f03_r04_ai_lessons_in_the_section_list_carry_their_label", async () => {
    const gateway = drillGateway([{ texts: [], source: "ai_made" }, { texts: [] }]);
    gateway.learning.suggestedAnswers = [{ level: 1, items: [], composing: true }];
    open(gateway);
    const list = await screen.findByRole("list", { name: en("page.list") });
    const [made, own] = within(list)
      .getAllByRole("heading")
      .map((heading) => heading.closest("li") as HTMLElement);
    expect(within(made as HTMLElement).getByText(enLib("source.ai_made"))).toBeInTheDocument();
    expect(within(own as HTMLElement).queryByText(enLib("source.ai_made"))).toBeNull();
    const region = await card();
    await within(region).findByText(en("suggested.composing"));
    for (const link of within(region).getAllByRole("link")) {
      expect(link.getAttribute("href")).toContain(sectionUuid(2));
    }
  });

  test("f03_r04_card_sits_after_own_sections", async () => {
    const after = (first: HTMLElement, second: HTMLElement) =>
      Boolean(first.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING);
    open(drillGateway([{ texts: [] }]));
    const list = await screen.findByRole("list", { name: en("page.list") });
    const region = await card();
    expect(after(list, region)).toBe(true);
    const drills = screen.getByRole("region", { name: en("drills.title") });
    const level = screen.getByRole("region", { name: en("level.title") });
    expect(after(level, drills)).toBe(true);
    expect(after(drills, list)).toBe(true);
    expect(within(drills).getAllByRole("link")).toHaveLength(5);
    cleanup();
    open(signedIn());
    const prompt = await screen.findByText(en("page.empty"));
    expect(after(prompt, await card())).toBe(true);
  });
});
