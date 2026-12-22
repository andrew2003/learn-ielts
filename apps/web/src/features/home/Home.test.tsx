import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test } from "vitest";

import { i18n } from "../../i18n/setup";
import { violationsIn } from "../../test/a11y";
import { GUIDED_ID, dailyItemId, makeDailyItem, makeDailySession } from "../../test/fake-daily";
import { DEFAULT_ME, FakeGateway } from "../../test/fake-gateway";
import { makePattern } from "../../test/fake-learning";
import { renderApp } from "../../test/render-app";
import { writeGuided, writeRun } from "./run-store";

const ht = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "home")(key, values);
const button = (name: string | RegExp) => screen.getByRole("button", { name });

function setOnline(value: boolean) {
  Object.defineProperty(navigator, "onLine", { configurable: true, value });
  window.dispatchEvent(new Event(value ? "online" : "offline"));
}

const grammar = (overrides: Parameters<typeof makeDailyItem>[1] = {}) =>
  makeDailyItem(2, {
    kind: "grammar_lesson",
    title: { vi: "Articles", en: "Articles" },
    minutes: 10,
    reason: { code: "REPEATED_ERROR", params: { count: 3, days: 7, error_code: "ART-01" } },
    target: { topic_code: "GR-2-04", section_id: null, pattern_id: null },
    ...overrides,
  });
const exercise = (overrides: Parameters<typeof makeDailyItem>[1] = {}) =>
  makeDailyItem(3, {
    kind: "listening_exercise",
    minutes: 15,
    reason: { code: "SOMETHING_NEW", params: {} },
    ...overrides,
  });

function served(items = [makeDailyItem(1), grammar(), exercise()]): FakeGateway {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.daily.session = makeDailySession(items);
  return gateway;
}

const itemRow = async (name: string) => {
  const heading = await screen.findByRole("heading", { name });
  const row = heading.closest("li");
  if (row === null) {
    throw new Error("the item has no row");
  }
  return row;
};

const openMenu = async (user: ReturnType<typeof userEvent.setup>, name: string) => {
  const row = await itemRow(name);
  const toggle = within(row).getByRole("button", { name: ht("edit.change") });
  if (toggle.getAttribute("aria-expanded") !== "true") {
    await user.click(toggle);
  }
  return row;
};

const bar = () => screen.queryByRole("region", { name: ht("bar.label") });
const progressCalls = (gateway: FakeGateway) =>
  gateway.daily.progress.map((entry) => `${entry.itemId.slice(-1)}:${entry.state}`);

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(() => {
  setOnline(true);
});

describe("today on Home", () => {
  test("f10_r02_home_shows_items_with_reasons", async () => {
    const gateway = served();
    gateway.daily.session = { ...gateway.daily.session, exam_in_days: 0, light: true };
    gateway.learning.patterns = [makePattern(1)];
    const view = renderApp({ path: "/", gateway });
    await screen.findByRole("heading", { name: ht("kind.vocab_review") });
    expect(screen.getByRole("heading", { name: "Articles" })).toBeVisible();
    expect(screen.getByRole("heading", { name: ht("kind.listening_exercise") })).toBeVisible();
    expect(screen.getByText(ht("reason.REVIEW_DUE", { count: 12 }))).toBeVisible();
    expect(
      screen.getByText(ht("reason.REPEATED_ERROR", { count: 3, days: 7, error: "ART-01" })),
    ).toBeVisible();
    expect(screen.getByText(ht("reason.UNKNOWN"))).toBeVisible();
    expect(screen.getByText(ht("minutes", { count: 15 }))).toBeVisible();
    expect(screen.getByText(ht("today.light"))).toBeVisible();
    expect(screen.getByText(ht("exam.today"))).toBeVisible();
    expect(screen.getByText(ht("numbers.week", { count: 45 }))).toBeVisible();
    expect(screen.getByText(ht("numbers.due", { count: 12 }))).toBeVisible();
    expect(await screen.findByRole("link", { name: ht("errors.all") })).toBeVisible();
    expect(document.body.textContent).not.toMatch(/SOMETHING_NEW|undefined|streak/i);
    expect(await violationsIn(view.container)).toEqual([]);
  });

  test.each(["en", "vi"] as const)(
    "f10_r02_a_repeated_error_without_a_name_keeps_its_reason (%s)",
    async (language) => {
      const text = (key: string, values: Record<string, string | number> = {}) =>
        i18n.getFixedT(language, "home")(key, values);
      const gateway = served([
        makeDailyItem(1, {
          kind: "error_fix",
          reason: { code: "REPEATED_ERROR", params: { count: 4, days: 7 } },
        }),
        exercise({ reason: { code: "REPEATED_ERROR", params: { count: 5 } } }),
      ]);
      gateway.me = { ...DEFAULT_ME, locale: language };
      renderApp({ path: "/", language, gateway });
      const sentence =
        language === "en"
          ? "You repeated one error 4 times in 7 days."
          : "Bạn lặp lại một lỗi 4 lần trong 7 ngày.";
      expect(await screen.findByText(sentence)).toBeVisible();
      expect(screen.getAllByText(text("reason.UNKNOWN"))).toHaveLength(1);
      expect(document.body.textContent).not.toMatch(/undefined|REPEATED_ERROR|\{\{/);
    },
  );

  test("f10_r02_edit_sends_latest_etag", async () => {
    const user = userEvent.setup();
    const gateway = served();
    const view = renderApp({ path: "/", gateway });
    const first = await openMenu(user, ht("kind.vocab_review"));
    await user.click(within(first).getByRole("button", { name: ht("edit.moveDown") }));
    await waitFor(() => {
      expect(gateway.daily.patches).toHaveLength(1);
    });
    await user.click(button(ht("today.start")));
    await waitFor(() => {
      expect(view.router.state.location.pathname).not.toBe("/");
    });
    await act(() => view.router.navigate("/"));
    const row = await openMenu(user, ht("kind.listening_exercise"));
    await user.click(within(row).getByRole("button", { name: ht("edit.remove") }));
    await waitFor(() => {
      expect(gateway.daily.patches).toHaveLength(2);
    });
    expect(gateway.daily.patches.map((patch) => patch.ifMatch)).toEqual(['"1"', '"3"']);
    expect(gateway.daily.patches[0]?.ops).toEqual([
      { op: "move", item_id: dailyItemId(1), to_index: 1 },
    ]);
  });

  test("f10_r02_stale_session_reloads", async () => {
    const user = userEvent.setup();
    const gateway = served();
    renderApp({ path: "/", gateway });
    const row = await openMenu(user, "Articles");
    gateway.daily.version = 9;
    await user.click(within(row).getByRole("button", { name: ht("edit.remove") }));
    expect(await screen.findByText(ht("problem.changed"))).toBeVisible();
    await waitFor(() => {
      expect(gateway.count("GET /api/v1/daily-session")).toBe(2);
    });
    expect(gateway.daily.patches).toHaveLength(1);
    expect(screen.getByRole("heading", { name: "Articles" })).toBeVisible();
  });

  test("f10_r02_add_nothing_shows_message", async () => {
    const user = userEvent.setup();
    const gateway = served();
    gateway.script("PATCH /api/v1/daily-session", {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "ops[0]", code: "NOTHING_TO_ADD" }],
    });
    renderApp({ path: "/", gateway });
    await user.click(await screen.findByRole("button", { name: ht("edit.add") }));
    const dialog = await screen.findByRole("dialog");
    await user.selectOptions(within(dialog).getByLabelText(ht("edit.kind")), "error_fix");
    await user.click(within(dialog).getByRole("button", { name: ht("edit.confirmAdd") }));
    expect(await screen.findByText(ht("problem.NOTHING_TO_ADD"))).toBeVisible();
    expect(screen.getAllByRole("listitem").length).toBeGreaterThanOrEqual(3);
    expect(gateway.daily.session.items).toHaveLength(3);
  });

  test("f10_r02_replace_defer_and_rebuild", async () => {
    const user = userEvent.setup();
    const gateway = served([makeDailyItem(1, { state: "paused" }), grammar()]);
    renderApp({ path: "/", gateway });
    const started = await openMenu(user, ht("kind.vocab_review"));
    expect(
      within(started).queryByRole("button", { name: ht("edit.replace") }),
    ).not.toBeInTheDocument();
    const row = await openMenu(user, "Articles");
    await user.click(within(row).getByRole("button", { name: ht("edit.replace") }));
    const dialog = await screen.findByRole("dialog");
    await user.selectOptions(within(dialog).getByLabelText(ht("edit.kind")), "grammar_review");
    await user.click(within(dialog).getByRole("button", { name: ht("edit.confirmReplace") }));
    await waitFor(() => {
      expect(gateway.daily.patches).toHaveLength(1);
    });
    await user.click(button(ht("edit.rebuild")));
    const again = await screen.findByRole("dialog");
    await user.selectOptions(within(again).getByLabelText(ht("edit.length")), "45");
    await user.click(within(again).getByRole("button", { name: ht("edit.confirmRebuild") }));
    expect(await screen.findByText(ht("today.planned", { count: 45 }))).toBeVisible();
    await user.click(
      within(await openMenu(user, "Articles")).getByRole("button", { name: ht("edit.defer") }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("heading", { name: "Articles" })).not.toBeInTheDocument();
    });
  });

  test("f10_r02_empty_and_done_sessions", async () => {
    const gateway = served([]);
    const view = renderApp({ path: "/", gateway });
    expect(await screen.findByText(ht("today.empty"))).toBeVisible();
    expect(button(ht("edit.add"))).toBeEnabled();
    view.unmount();

    const done = served([makeDailyItem(1, { state: "done" })]);
    done.daily.session = { ...done.daily.session, state: "done" };
    renderApp({ path: "/", gateway: done });
    expect(await screen.findByText(ht("today.done"))).toBeVisible();
    expect(button(ht("edit.add"))).toBeEnabled();
    expect(screen.queryByRole("button", { name: ht("today.start") })).not.toBeInTheDocument();
  });

  test("f10_r07_start_saves_progress_then_navigates", async () => {
    const user = userEvent.setup();
    const gateway = served();
    const endpoint = `POST /api/v1/daily-session/items/${dailyItemId(1)}/progress`;
    gateway.script(endpoint, { status: 500, code: "INTERNAL" });
    const view = renderApp({ path: "/", gateway });
    await user.click(await screen.findByRole("button", { name: ht("today.start") }));
    expect(await screen.findByText(ht("problem.failed"))).toBeVisible();
    expect(view.router.state.location.pathname).toBe("/");

    gateway.delayNext(endpoint, 50);
    await user.click(button(ht("today.start")));
    expect(view.router.state.location.pathname).toBe("/");
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/vocabulary/review");
    });
    expect(progressCalls(gateway)[0]).toBe("1:in_progress");
    const keys = gateway.calls.filter((call) => call.path.endsWith("/progress")).map((c) => c.key);
    expect(keys[1]).toBe(keys[0]);
  });

  test("f10_r07_continue_resumes_paused_item", async () => {
    const user = userEvent.setup();
    const gateway = served([
      makeDailyItem(1, { state: "done" }),
      exercise({ state: "pending" }),
      grammar({ state: "paused" }),
    ]);
    const view = renderApp({ path: "/", gateway });
    await user.click(await screen.findByRole("button", { name: ht("today.continue") }));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/grammar/lesson/GR-2-04");
    });
    expect(progressCalls(gateway)).toEqual(["2:in_progress"]);
  });

  test("f10_r07_done_next_runs_in_order", async () => {
    const user = userEvent.setup();
    const pattern = makePattern(4).id;
    const gateway = served([
      exercise({ item_id: dailyItemId(1) }),
      makeDailyItem(2, {
        kind: "error_fix",
        target: { topic_code: null, section_id: null, pattern_id: pattern },
      }),
    ]);
    const view = renderApp({ path: "/", gateway });
    await user.click(await screen.findByRole("button", { name: ht("today.start") }));
    await user.click(await screen.findByRole("button", { name: ht("bar.doneNext") }));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe(`/error-book/patterns/${pattern}`);
    });
    expect(progressCalls(gateway)).toEqual(["1:in_progress", "1:done", "2:in_progress"]);
    await user.click(await screen.findByRole("button", { name: ht("bar.doneNext") }));
    expect(await screen.findByText(ht("bar.finished"))).toBeVisible();
    expect(progressCalls(gateway).at(-1)).toBe("2:done");
    await user.click(screen.getByRole("link", { name: ht("bar.home") }));
    await screen.findByText(ht("today.done"));
    await act(() => view.router.navigate("/library"));
    expect(bar()).not.toBeInTheDocument();
  });

  test("f10_r07_an_old_finish_never_hides_a_later_run", async () => {
    const user = userEvent.setup();
    const gateway = served([exercise({ item_id: dailyItemId(1) })]);
    const view = renderApp({ path: "/", gateway });
    const visit = (path: string) => act(() => view.router.navigate(path));
    await user.click(await screen.findByRole("button", { name: ht("today.start") }));
    await visit("/library");
    await user.click(await screen.findByRole("button", { name: ht("bar.doneNext") }));
    expect(await screen.findByText(ht("bar.finished"))).toBeVisible();

    await visit("/");
    await visit("/library");
    expect(bar()).not.toBeInTheDocument();

    gateway.daily.session = makeDailySession([
      exercise({ item_id: dailyItemId(1), state: "done" }),
      exercise({ item_id: dailyItemId(2) }),
      exercise({ item_id: dailyItemId(3) }),
    ]);
    await visit("/");
    await user.click(await screen.findByRole("button", { name: ht("today.continue") }));
    await screen.findByRole("button", { name: ht("bar.doneNext") });
    const [first, second, third] = gateway.daily.session.items;
    if (first === undefined || second === undefined || third === undefined) {
      throw new Error("the session lost an item");
    }
    gateway.daily.session = {
      ...gateway.daily.session,
      items: [first, { ...second, state: "done" }, third],
    };
    await visit("/library");
    act(() => {
      window.dispatchEvent(new Event("visibilitychange"));
    });
    expect(await screen.findByRole("button", { name: ht("bar.continue") })).toBeVisible();
    expect(screen.queryByText(ht("bar.finished"))).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: ht("bar.continue") }));
    await user.click(await screen.findByRole("button", { name: ht("bar.pause") }));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/");
    });
    await visit("/library");
    expect(bar()).not.toBeInTheDocument();
  });

  test("f10_r07_pause_goes_home_and_hides_the_bar", async () => {
    const user = userEvent.setup();
    const gateway = served([exercise({ item_id: dailyItemId(1) })]);
    const view = renderApp({ path: "/", gateway });
    await user.click(await screen.findByRole("button", { name: ht("today.start") }));
    await act(() => view.router.navigate("/library"));
    await user.click(await screen.findByRole("link", { name: ht("bar.back") }));
    expect(view.router.state.location.pathname).toBe("/listening/practice");
    await user.click(await screen.findByRole("button", { name: ht("bar.pause") }));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/");
    });
    expect(progressCalls(gateway).at(-1)).toBe("1:paused");
    expect(await screen.findByRole("button", { name: ht("today.continue") })).toBeVisible();
    await act(() => view.router.navigate("/library"));
    expect(bar()).not.toBeInTheDocument();
  });

  test("f10_r07_one_way_back_to_a_running_guided_lesson", async () => {
    const gateway = served([makeDailyItem(1, { kind: "listening_guided", state: "in_progress" })]);
    writeRun(DEFAULT_ME.id, "2026-12-22");
    writeGuided(DEFAULT_ME.id, GUIDED_ID);
    renderApp({ path: "/library", gateway });
    expect(await screen.findByRole("link", { name: ht("bar.guided") })).toHaveAttribute(
      "href",
      `/listening/guided?session=${GUIDED_ID}`,
    );
    expect(screen.queryByRole("link", { name: ht("bar.back") })).not.toBeInTheDocument();
  });

  test("f10_r07_other_account_has_no_run_bar", async () => {
    const user = userEvent.setup();
    const gateway = served();
    const view = renderApp({ path: "/", gateway });
    await user.click(await screen.findByRole("button", { name: ht("today.start") }));
    expect(await screen.findByRole("region", { name: ht("bar.label") })).toBeVisible();
    view.unmount();

    const other = served();
    other.me = { ...DEFAULT_ME, id: "0192f3c0-0000-7000-8000-000000000002" };
    const theirs = renderApp({ path: "/library", gateway: other });
    await screen.findByRole("heading", { level: 1 });
    expect(bar()).not.toBeInTheDocument();
    expect(other.count("GET /api/v1/daily-session")).toBe(0);
    theirs.unmount();

    gateway.daily.session = makeDailySession([makeDailyItem(1)], { date: "2026-12-23" });
    const next = renderApp({ path: "/library", gateway });
    await waitFor(() => {
      expect(localStorage.getItem(`learn-ielts.daily-run.${DEFAULT_ME.id}`)).toBeNull();
    });
    expect(bar()).not.toBeInTheDocument();
    next.unmount();
    const calls = gateway.count("GET /api/v1/daily-session");
    renderApp({ path: "/library", gateway });
    await screen.findByRole("heading", { level: 1 });
    expect(gateway.count("GET /api/v1/daily-session")).toBe(calls);
  });

  test("f10_r02_offline_disables_edits", async () => {
    const user = userEvent.setup();
    const gateway = served();
    const view = renderApp({ path: "/", gateway });
    const row = await openMenu(user, ht("kind.vocab_review"));
    act(() => {
      setOnline(false);
    });
    expect(screen.getByText(ht("today.offline"))).toBeVisible();
    expect(within(row).getByRole("button", { name: ht("edit.remove") })).toBeDisabled();
    expect(button(ht("edit.rebuild"))).toBeDisabled();
    expect(button(ht("edit.add"))).toBeDisabled();
    await user.click(button(ht("today.start")));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/vocabulary/review");
    });
    expect(gateway.daily.progress).toHaveLength(0);
  });

  test("f10_r02_offline_blocks_starting_other_items", async () => {
    const gateway = served([grammar()]);
    renderApp({ path: "/", gateway });
    await screen.findByRole("heading", { name: "Articles" });
    act(() => {
      setOnline(false);
    });
    expect(button(ht("today.start"))).toBeDisabled();
  });

  test("f10_r07_a_new_learner_reaches_the_first_run_before_a_session_is_built", async () => {
    const gateway = served();
    gateway.identity.served = true;
    gateway.identity.profile = { ...gateway.identity.profile, onboarding_done: false };
    gateway.delayNext("GET /api/v1/me/profile", 40);
    const view = renderApp({ path: "/", gateway });
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/welcome");
    });
    expect(gateway.count("GET /api/v1/daily-session")).toBe(0);
  });

  test.each([0, 3, 300])(
    "f10_r02_rebuild_offers_only_a_length_the_server_takes (%i planned)",
    async (planned) => {
      const user = userEvent.setup();
      const gateway = served([]);
      gateway.daily.session = makeDailySession([], { minutes_planned: planned });
      renderApp({ path: "/", gateway });
      await user.click(await screen.findByRole("button", { name: ht("edit.rebuild") }));
      const dialog = await screen.findByRole("dialog");
      expect(within(dialog).getByLabelText(ht("edit.length"))).toHaveValue("30");
      expect(
        within(dialog).queryByRole("option", { name: ht("minutes", { count: planned }) }),
      ).not.toBeInTheDocument();
    },
  );

  test("f10_r02_an_emptied_list_is_not_praised", async () => {
    const gateway = served([]);
    gateway.daily.session = { ...gateway.daily.session, state: "done", minutes_planned: 0 };
    renderApp({ path: "/", gateway });
    expect(await screen.findByText(ht("today.empty"))).toBeVisible();
    expect(screen.queryByText(ht("today.done"))).not.toBeInTheDocument();
  });

  test("f10_r02_focus_stays_in_the_session_after_a_change", async () => {
    const user = userEvent.setup();
    const gateway = served();
    renderApp({ path: "/", gateway });
    const title = () => screen.getByRole("heading", { name: ht("today.title") });
    const endpoint = "PATCH /api/v1/daily-session";

    const moved = await openMenu(user, ht("kind.vocab_review"));
    gateway.delayNext(endpoint, 30);
    await user.click(within(moved).getByRole("button", { name: ht("edit.moveDown") }));
    await waitFor(() => {
      expect(document.activeElement).toBe(
        within(moved).getByRole("button", { name: ht("edit.change") }),
      );
    });

    const removed = await openMenu(user, "Articles");
    gateway.delayNext(endpoint, 30);
    await user.click(within(removed).getByRole("button", { name: ht("edit.remove") }));
    await waitFor(() => {
      expect(removed).not.toBeInTheDocument();
      expect(document.activeElement).toBe(title());
    });

    await user.click(button(ht("edit.add")));
    const dialog = await screen.findByRole("dialog");
    gateway.delayNext(endpoint, 30);
    await user.click(within(dialog).getByRole("button", { name: ht("edit.confirmAdd") }));
    await waitFor(() => {
      expect(document.activeElement).toBe(title());
    });
  });

  test("f10_r02_the_exam_countdown_comes_after_the_errors", async () => {
    const gateway = served();
    gateway.daily.session = { ...gateway.daily.session, exam_in_days: 12 };
    renderApp({ path: "/", gateway });
    const countdown = await screen.findByText(ht("exam.days", { count: 12 }));
    const errors = screen.getByRole("link", { name: ht("errors.all") });
    expect(errors.compareDocumentPosition(countdown) & Node.DOCUMENT_POSITION_FOLLOWING).not.toBe(
      0,
    );
  });

  test("f10_r02_offline_error_summary_says_so", async () => {
    const gateway = served();
    const view = renderApp({ path: "/library", gateway });
    await screen.findByRole("heading", { level: 1 });
    act(() => {
      setOnline(false);
    });
    await act(() => view.router.navigate("/"));
    expect(await screen.findByText(ht("errors.offline"))).toBeVisible();
    expect(screen.getByText(ht("today.offlineEmpty"), { exact: false })).toBeVisible();
  });
});
