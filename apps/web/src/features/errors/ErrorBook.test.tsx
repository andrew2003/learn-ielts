import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import "../../test/idb";
import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { SECTION_ID, errorId, makeError, makePattern, patternId } from "../../test/fake-learning";
import { renderApp } from "../../test/render-app";
import { setViewport } from "../../test/viewport";
import { i18n } from "../../i18n/setup";
import { ERROR_BOOK_PREFS_KEY, setErrorBookClock } from "./prefs";

const en = i18n.getFixedT("en", "errors");
const enApp = i18n.getFixedT("en", "app");
const viText = i18n.getFixedT("vi", "errors");

function seed(
  count: number,
  tweak: (n: number) => Partial<ReturnType<typeof makePattern>> = () => ({}),
) {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.learning.patterns = Array.from({ length: count }, (_, at) =>
    makePattern(at + 1, { cause: "NOT_HEARD", ...tweak(at + 1) }),
  );
  for (const pattern of gateway.learning.patterns) {
    gateway.learning.errorsOf.set(pattern.id, [
      makeError(Number(pattern.id.slice(-4)), pattern.id, { cause: pattern.cause }),
    ]);
  }
  return gateway;
}

const open = (gateway: FakeGateway, path = "/error-book/to-fix") =>
  renderApp({ gateway, path, language: "en" });

const card = async (name: string): Promise<HTMLElement> => {
  const list = await screen.findByRole("list", { name: en("toFix.list") });
  const found = within(list)
    .getAllByRole("listitem")
    .find((item) => item.textContent.includes(name));
  if (found === undefined) {
    throw new Error(`No card with ${name}`);
  }
  return found;
};

const lastQuery = (gateway: FakeGateway) => gateway.learning.patternQueries.at(-1) ?? "";

beforeEach(() => {
  localStorage.clear();
  setViewport(1280);
});

afterEach(() => {
  cleanup();
  setErrorBookClock(null);
  localStorage.clear();
});

describe("menu and tabs", () => {
  test("f09_r01_menu_entry_opens_the_to_fix_tab_and_tabs_are_urls", async () => {
    const user = userEvent.setup();
    const view = open(seed(1), "/");
    const menu = await screen.findByRole("navigation", { name: "Main menu" });
    await user.click(within(menu).getByRole("link", { name: /Error book/ }));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/error-book/to-fix");
    });
    expect(await screen.findAllByRole("tab")).toHaveLength(4);
    await user.click(screen.getByRole("tab", { name: en("tab.fixed") }));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/error-book/fixed");
    });
    expect(screen.queryByText(enApp("soon.message"))).not.toBeInTheDocument();
  });

  test("f09_r01_an_unknown_tab_is_the_not_found_page", async () => {
    open(seed(1), "/error-book/nothing");
    expect(await screen.findByRole("heading", { level: 1, name: "Page not found" })).toBeVisible();
  });
});

describe("to fix", () => {
  test("f09_r02_to_fix_asks_for_three_by_default_and_the_learner_can_change_it", async () => {
    const user = userEvent.setup();
    const gateway = seed(6);
    const view = open(gateway);
    const select = await screen.findByLabelText(en("toFix.countLabel"));
    expect(select).toHaveValue("3");
    expect(lastQuery(gateway)).toContain("tab=to_fix");
    expect(lastQuery(gateway)).toContain("limit=3");
    expect(await screen.findAllByRole("heading", { level: 3 })).toHaveLength(3);
    await user.selectOptions(select, "5");
    await waitFor(() => {
      expect(lastQuery(gateway)).toContain("limit=5");
    });
    expect(screen.getByLabelText(en("toFix.countLabel"))).toHaveFocus();
    expect(JSON.parse(localStorage.getItem(ERROR_BOOK_PREFS_KEY) ?? "{}")).toMatchObject({
      count: 5,
    });
    view.unmount();
    open(gateway);
    expect(await screen.findByLabelText(en("toFix.countLabel"))).toHaveValue("5");
    cleanup();
    localStorage.setItem(ERROR_BOOK_PREFS_KEY, "{garbage");
    open(gateway);
    expect(await screen.findByLabelText(en("toFix.countLabel"))).toHaveValue("3");
  });

  test("f09_r10_each_card_says_why_in_words_and_never_shows_a_number", async () => {
    const gateway = seed(2, (n) =>
      n === 1
        ? { priority: 820, reasons: ["REPEATED", "RECENT"] }
        : { priority: 731, reasons: ["MYSTERY" as never] },
    );
    open(gateway);
    expect(await screen.findByText(en("reason.REPEATED"))).toBeVisible();
    expect(screen.getByText(en("reason.RECENT"))).toBeVisible();
    expect(screen.getAllByRole("list", { name: en("reasonsLabel") })).toHaveLength(1);
    expect(document.body.textContent).not.toMatch(/820|731/);
    expect(screen.getAllByText(en("count7d", { count: 4 }))).toHaveLength(2);
  });

  test("f09_r02_later_hides_a_card_for_a_day_and_the_list_still_has_the_chosen_number", async () => {
    const user = userEvent.setup();
    let time = Date.parse("2026-12-14T10:00:00Z");
    setErrorBookClock(() => time);
    const gateway = seed(4);
    const view = open(gateway);
    const first = await card(
      en("pattern.name", {
        type: en("pattern.code.FORM_COMPLETION"),
        cause: en("cause.NOT_HEARD"),
      }),
    );
    expect(await screen.findAllByRole("heading", { level: 3 })).toHaveLength(3);
    await user.click(within(first).getByRole("button", { name: en("fix.later") }));
    await waitFor(() => {
      expect(lastQuery(gateway)).toContain("limit=4");
    });
    await waitFor(() => {
      expect(screen.getAllByRole("heading", { level: 3 })).toHaveLength(3);
    });
    expect(screen.getByText(en("toFix.snoozed", { count: 1 }))).toBeVisible();
    expect(screen.queryByText(patternId(1))).not.toBeInTheDocument();
    view.unmount();
    time += 25 * 3_600_000;
    open(gateway);
    await waitFor(() => {
      expect(lastQuery(gateway)).toContain("limit=3");
    });
    expect(screen.queryByText(en("toFix.snoozed", { count: 1 }))).not.toBeInTheDocument();
  });

  test("f09_r02_show_again_brings_the_set_aside_cards_back_at_once", async () => {
    const user = userEvent.setup();
    const gateway = seed(4);
    open(gateway);
    const first = await card(en("count7d", { count: 4 }));
    await user.click(within(first).getByRole("button", { name: en("fix.later") }));
    await user.click(await screen.findByRole("button", { name: en("toFix.showAgain") }));
    await waitFor(() => {
      expect(lastQuery(gateway)).toContain("limit=3");
    });
    expect(screen.queryByText(en("toFix.snoozed", { count: 1 }))).not.toBeInTheDocument();
  });

  test("f09_r08_fix_now_opens_the_tool_and_sends_no_status_call", async () => {
    const user = userEvent.setup();
    const gateway = seed(1);
    const view = open(gateway);
    const button = await screen.findByRole("button", { name: en("fix.now") });
    await waitFor(() => {
      expect(button).toBeEnabled();
    });
    await user.click(button);
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe(`/listening/sections/${SECTION_ID}`);
    });
    expect(gateway.learning.statusCalls).toEqual([]);
  });

  test("f09_r08_a_soon_target_is_labelled_and_careless_has_no_button", async () => {
    const gateway = seed(2, (n) => ({ cause: n === 1 ? "UNKNOWN_WORD" : "CARELESS", count_7d: 1 }));
    open(gateway);
    expect(await screen.findByText(en("fix.soon"))).toBeVisible();
    expect(screen.getByText(en("fix.note"))).toBeVisible();
    expect(screen.getAllByRole("button", { name: en("fix.now") })).toHaveLength(1);
  });

  test("f09_r09_careless_three_times_asks_again_and_keep_silences_until_three_more", async () => {
    const user = userEvent.setup();
    const gateway = seed(1, () => ({ cause: "CARELESS", count_7d: 3 }));
    const view = open(gateway);
    expect(await screen.findByText(en("careless.message", { count: 3 }))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("careless.keep") }));
    expect(screen.queryByText(en("careless.message", { count: 3 }))).not.toBeInTheDocument();
    view.unmount();
    open(gateway);
    await screen.findByRole("heading", { level: 3 });
    expect(screen.queryByText(en("careless.message", { count: 3 }))).not.toBeInTheDocument();
    cleanup();
    localStorage.clear();
    gateway.learning.patterns = [makePattern(1, { cause: "CARELESS", count_7d: 2 })];
    open(gateway);
    await screen.findByRole("heading", { level: 3 });
    expect(screen.queryByText(en("careless.message", { count: 2 }))).not.toBeInTheDocument();
    cleanup();
    gateway.learning.patterns = [makePattern(1, { cause: "CARELESS", count_7d: 6 })];
    const again = open(gateway);
    expect(await screen.findByText(en("careless.message", { count: 6 }))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("careless.look") }));
    await waitFor(() => {
      expect(again.router.state.location.pathname).toBe(`/error-book/patterns/${patternId(1)}`);
    });
  });

  test("f09_r03_only_a_click_marks_fixed", async () => {
    const user = userEvent.setup();
    const gateway = seed(2, (n) => ({ suggest_fixed: n === 1 }));
    open(gateway);
    expect(await screen.findByText(en("suggest.message"))).toBeVisible();
    expect(gateway.learning.statusCalls).toEqual([]);
    expect(screen.getAllByText(en("suggest.message"))).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: en("suggest.mark") }));
    await waitFor(() => {
      expect(gateway.learning.statusCalls).toHaveLength(1);
    });
    expect(gateway.learning.statusCalls[0]).toEqual({
      id: patternId(1),
      body: { status: "fixed" },
    });
    expect(gateway.keys.at(-1)).toMatch(/^[0-9a-f-]{36}$/);
    await waitFor(() => {
      expect(screen.getAllByRole("heading", { level: 3 })).toHaveLength(1);
    });
  });

  test("f09_r03_focus_returns_to_the_heading_after_each_card_action", async () => {
    const user = userEvent.setup();
    const gateway = seed(3, (n) => ({
      suggest_fixed: n === 1,
      ...(n === 2 ? { cause: "CARELESS", count_7d: 3 } : {}),
      ...(n === 3 ? { suggest_fixed: true } : {}),
    }));
    open(gateway);
    const heading = await screen.findByRole("heading", { level: 2, name: en("toFix.heading") });
    await user.click(await screen.findByRole("button", { name: en("careless.keep") }));
    expect(heading).toHaveFocus();
    heading.blur();
    const notYet = screen.getAllByRole("button", { name: en("suggest.notYet") });
    await user.click(notYet[0] as HTMLElement);
    expect(heading).toHaveFocus();
    heading.blur();
    await user.click(screen.getByRole("button", { name: en("suggest.mark") }));
    await waitFor(() => {
      expect(gateway.learning.statusCalls).toHaveLength(1);
    });
    await waitFor(() => {
      expect(heading).toHaveFocus();
    });
  });

  test("f09_r03_not_yet_hides_the_strip_and_sends_nothing", async () => {
    const user = userEvent.setup();
    const gateway = seed(1, () => ({ suggest_fixed: true }));
    open(gateway);
    await user.click(await screen.findByRole("button", { name: en("suggest.notYet") }));
    expect(screen.queryByText(en("suggest.message"))).not.toBeInTheDocument();
    expect(gateway.learning.statusCalls).toEqual([]);
  });

  test("f09_r04_example_hides_answers_while_an_exam_is_open", async () => {
    const gateway = seed(2);
    const locked = makeError(1, patternId(1), { answers_locked: true });
    delete locked.given;
    delete locked.correct;
    gateway.learning.errorsOf.set(patternId(1), [locked]);
    open(gateway);
    expect(await screen.findByText(en("answersLocked"))).toBeVisible();
    expect(
      await screen.findByText(en("youWrote", { given: "ten", correct: "nine" })),
    ).toBeVisible();
  });

  test("f09_r04_a_failed_example_keeps_the_card_and_offers_retry", async () => {
    const user = userEvent.setup();
    const gateway = seed(1);
    gateway.learning.fail("getErrorPattern", { status: 500, code: "INTERNAL" });
    open(gateway);
    expect(await screen.findByText(en("example.failed"), { exact: false })).toBeVisible();
    expect(screen.getByRole("heading", { level: 3 })).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("retry") }));
    expect(
      await screen.findByText(en("youWrote", { given: "ten", correct: "nine" })),
    ).toBeVisible();
  });
});

describe("all and fixed", () => {
  test("f09_r01_all_tab_filters_skill_on_the_server_and_cause_code_on_the_device", async () => {
    const user = userEvent.setup();
    const gateway = seed(0);
    gateway.learning.patterns = Array.from({ length: 120 }, (_, at) =>
      makePattern(at + 1, {
        cause: at === 60 ? "SPELLING" : "TRAP",
        code: at === 60 ? "FORM_COMPLETION" : "MATCHING",
      }),
    );
    open(gateway, "/error-book/all");
    await screen.findAllByRole("heading", { level: 3 });
    await user.selectOptions(screen.getByLabelText(en("filter.skill")), "listening");
    await waitFor(() => {
      expect(lastQuery(gateway)).toContain("skill=listening");
    });
    await user.selectOptions(screen.getByLabelText(en("filter.cause")), "SPELLING");
    await waitFor(() => {
      expect(screen.getAllByRole("heading", { level: 3 })).toHaveLength(1);
    });
    expect(screen.getByRole("heading", { level: 3 })).toHaveTextContent(
      "Form completion: spelling",
    );
  });

  test("f09_r01_a_filter_stops_after_ten_pages_and_says_so", async () => {
    const user = userEvent.setup();
    const gateway = seed(0);
    gateway.learning.patterns = Array.from({ length: 600 }, (_, at) =>
      makePattern(at + 1, { cause: "TRAP" }),
    );
    open(gateway, "/error-book/all");
    await screen.findAllByRole("heading", { level: 3 });
    await user.selectOptions(screen.getByLabelText(en("filter.cause")), "SPELLING");
    expect(await screen.findByText(en("truncated"), {}, { timeout: 5000 })).toBeVisible();
    expect(gateway.learning.patternQueries.length).toBeLessThanOrEqual(12);
  });

  test("f09_r01_an_unknown_code_or_cause_shows_other", async () => {
    const gateway = seed(0);
    gateway.learning.patterns = [makePattern(1, { code: "ABC-01", cause: "BRAND_NEW" })];
    open(gateway, "/error-book/all");
    expect(await screen.findByRole("heading", { level: 3 })).toHaveTextContent("Other: Other");
  });

  test("f09_r12_the_cause_in_the_url_turns_the_filter_on", async () => {
    const gateway = seed(0);
    gateway.learning.patterns = [
      makePattern(1, { cause: "SPELLING" }),
      makePattern(2, { cause: "TRAP" }),
    ];
    open(gateway, "/error-book/all?cause=SPELLING");
    expect(await screen.findByLabelText(en("filter.cause"))).toHaveValue("SPELLING");
    await waitFor(() => {
      expect(screen.getAllByRole("heading", { level: 3 })).toHaveLength(1);
    });
  });

  test("f09_r03_reopen_from_the_fixed_tab_and_a_conflict_is_explained", async () => {
    const user = userEvent.setup();
    const gateway = seed(0);
    gateway.learning.patterns = [makePattern(1, { status: "fixed" })];
    gateway.learning.fail("setErrorPatternStatus", { status: 409, code: "INVALID_STATUS_CHANGE" });
    open(gateway, "/error-book/fixed");
    const button = await screen.findByRole("button", { name: en("reopen") });
    await user.click(button);
    expect(await screen.findByText(en("problem.changed"))).toBeVisible();
    const reads = gateway.learning.patternQueries.length;
    expect(reads).toBeGreaterThanOrEqual(2);
    await user.click(screen.getByRole("button", { name: en("reopen") }));
    await waitFor(() => {
      expect(gateway.learning.statusCalls.at(-1)?.body).toEqual({ status: "reopen" });
    });
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: en("reopen") })).not.toBeInTheDocument();
    });
  });

  test("f09_r03_a_second_click_while_the_first_runs_sends_one_call", async () => {
    const user = userEvent.setup();
    const gateway = seed(0);
    gateway.learning.patterns = [makePattern(1, { status: "fixed" })];
    gateway.delayNext(`POST /api/v1/error-patterns/${patternId(1)}/status`, 150);
    open(gateway, "/error-book/fixed");
    const button = await screen.findByRole("button", { name: en("reopen") });
    await user.dblClick(button);
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: en("reopen") })).not.toBeInTheDocument();
    });
    expect(gateway.learning.statusCalls).toHaveLength(1);
  });
});

describe("detail", () => {
  test("f09_r01_detail_changes_a_cause_and_keeps_the_row_on_failure", async () => {
    const user = userEvent.setup();
    const gateway = seed(1);
    open(gateway, `/error-book/patterns/${patternId(1)}`);
    const select = await screen.findByLabelText(en("detail.cause"));
    await user.selectOptions(select, "TRAP");
    await user.click(screen.getByRole("button", { name: en("detail.change") }));
    expect(await screen.findByText(en("detail.saved"))).toBeVisible();
    expect(gateway.learning.errorUpdates[0]).toEqual({ id: errorId(1), body: { cause: "TRAP" } });
    expect(gateway.keys.at(-1)).toMatch(/^[0-9a-f-]{36}$/);
    gateway.learning.fail("updateError", { status: 422, code: "VALIDATION_FAILED" });
    await user.selectOptions(screen.getByLabelText(en("detail.cause")), "SPELLING");
    await user.click(screen.getByRole("button", { name: en("detail.change") }));
    expect(await screen.findByText(en("detail.problem.invalid"))).toBeVisible();
    expect(screen.getByLabelText(en("detail.cause"))).toBeVisible();
    expect(screen.getByRole("link", { name: en("detail.result") })).toBeVisible();
    expect(screen.getByRole("link", { name: en("detail.tool") })).toHaveAttribute(
      "href",
      `/listening/sections/${SECTION_ID}`,
    );
  });

  test("f09_r01_detail_keeps_the_rows_when_load_more_fails", async () => {
    const user = userEvent.setup();
    const gateway = seed(1);
    gateway.learning.errorsOf.set(
      patternId(1),
      Array.from({ length: 25 }, (_, at) => makeError(at + 1, patternId(1))),
    );
    open(gateway, `/error-book/patterns/${patternId(1)}`);
    expect(await screen.findAllByLabelText(en("detail.cause"))).toHaveLength(20);
    gateway.learning.fail("getErrorPattern", { status: 500, code: "INTERNAL" });
    await user.click(screen.getByRole("button", { name: en("loadMore") }));
    await user.click(await screen.findByRole("button", { name: enApp("states.retry") }));
    await waitFor(() => {
      expect(screen.getAllByLabelText(en("detail.cause"))).toHaveLength(25);
    });
  });

  test("f09_r01_detail_of_an_unknown_pattern_is_the_not_found_page", async () => {
    open(seed(1), `/error-book/patterns/${patternId(99)}`);
    expect(await screen.findByRole("heading", { level: 1, name: "Page not found" })).toBeVisible();
  });

  test("f09_r01_detail_marks_errors_that_are_not_counted", async () => {
    const gateway = seed(1);
    gateway.learning.errorsOf.set(patternId(1), [
      makeError(1, patternId(1), { excluded_reason: "DISPUTED", disputed: true }),
    ]);
    open(gateway, `/error-book/patterns/${patternId(1)}`);
    expect(
      await screen.findByText(en("detail.notCounted", { reason: en("excluded.DISPUTED") })),
    ).toBeVisible();
  });
});

describe("states", () => {
  test("f09_r01_error_book_states_and_viewport", async () => {
    const user = userEvent.setup();
    const empty = seed(0);
    const view = open(empty);
    expect(await screen.findByText(en("toFix.empty"))).toBeVisible();
    expect(screen.getByRole("link", { name: en("toFix.toPractice") })).toHaveAttribute(
      "href",
      "/listening/practice",
    );
    view.unmount();

    const broken = seed(1);
    broken.learning.fail("listErrorPatterns", { status: 500, code: "INTERNAL" });
    open(broken);
    await user.click(await screen.findByRole("button", { name: enApp("states.retry") }));
    expect(await screen.findByRole("heading", { level: 3 })).toBeVisible();
    cleanup();

    setViewport(360);
    const dark = open(seed(3), "/error-book/to-fix");
    await screen.findAllByRole("heading", { level: 3 });
    expect(await violationsIn(dark.container)).toEqual([]);
    cleanup();

    const viGateway = seed(1);
    viGateway.me = { ...viGateway.me, locale: "vi" };
    const vi_ = renderApp({
      gateway: viGateway,
      path: "/error-book/to-fix",
      language: "vi",
      theme: "dark",
    });
    expect(await screen.findByRole("tab", { name: viText("tab.to-fix") })).toBeVisible();
    expect(await violationsIn(vi_.container)).toEqual([]);
  });

  test("f09_r01_offline_disables_the_write_buttons", async () => {
    const gateway = seed(1, () => ({ suggest_fixed: true }));
    open(gateway);
    const mark = await screen.findByRole("button", { name: en("suggest.mark") });
    const offline = vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    window.dispatchEvent(new Event("offline"));
    expect(await screen.findByText(en("offline"))).toBeVisible();
    await waitFor(() => {
      expect(mark).toBeDisabled();
    });
    offline.mockRestore();
    window.dispatchEvent(new Event("online"));
  });

  test("f09_r01_all_and_fixed_tabs_have_their_own_empty_text", async () => {
    const gateway = seed(0);
    const view = open(gateway, "/error-book/all");
    expect(await screen.findByText(en("all.empty"))).toBeVisible();
    view.unmount();
    open(gateway, "/error-book/fixed");
    expect(await screen.findByText(en("fixed.empty"))).toBeVisible();
  });
});
