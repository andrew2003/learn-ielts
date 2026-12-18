import { screen, within } from "@testing-library/react";
import { describe, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { gr, grVi, makeToday, makeTopic, open, signedIn } from "./harness";

describe("today", () => {
  test("f08_r01_the_error_book_links_to_the_grammar_map_and_the_menu_opens_today", async () => {
    const gateway = signedIn();
    const view = open("/grammar", gateway);
    expect(await screen.findByRole("tab", { name: gr("tab.today"), selected: true })).toBeVisible();
    const menu = screen.getByRole("navigation", { name: "Main menu" });
    const link = within(menu).getByRole("link", { name: /Grammar/ });
    expect(link).toHaveAttribute("href", "/grammar");
    expect(within(link).queryByText("Soon")).not.toBeInTheDocument();
    view.unmount();
  });

  test("f08_r01_today_lists_items_with_reasons_and_a_resume_banner", async () => {
    const gateway = signedIn();
    gateway.grammar.today = {
      items: [
        makeToday("GR-2-04", "new_lesson", {
          reason: { code: "NEXT_TOPIC", params: {} },
        }),
        makeToday("GR-2-05", "review", {
          mastery: "learning",
          reason: { code: "REVIEW_DUE", params: {} },
        }),
        makeToday("GR-3-01", "repeated_error", {
          reason: { code: "REPEATED_ERROR", params: { count: 3, days: 5, error_code: "ART-01" } },
        }),
        makeToday("GR-3-02", "new_lesson", { reason: { code: "SOMETHING_NEW", params: {} } }),
      ],
      resume: {
        session_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4001",
        topic_code: "GR-2-04",
        step: "rule",
      },
    };
    open("/grammar", gateway);
    await screen.findByText(gr("reason.NEXT_TOPIC"));
    const list = within(screen.getByRole("tabpanel")).getByRole("list");
    const rows = within(list).getAllByRole("listitem");
    expect(rows).toHaveLength(4);
    expect(
      within(rows[0] as HTMLElement).getByRole("heading", { name: "Topic GR-2-04" }),
    ).toBeVisible();
    expect(within(rows[0] as HTMLElement).getByText(gr("today.kind.new_lesson"))).toBeVisible();
    expect(
      within(rows[0] as HTMLElement).getByText(gr("today.minutes", { count: 10 })),
    ).toBeVisible();
    expect(within(rows[0] as HTMLElement).getByText(gr("reason.NEXT_TOPIC"))).toBeVisible();
    expect(
      within(rows[2] as HTMLElement).getByText(
        gr("reason.REPEATED_ERROR", { count: 3, days: 5, error_code: "ART-01" }),
      ),
    ).toBeVisible();
    expect(within(rows[1] as HTMLElement).getByRole("link", { name: /Review/ })).toHaveAttribute(
      "href",
      "/grammar/review/GR-2-05",
    );
    expect(within(rows[0] as HTMLElement).getByRole("link", { name: /Start/ })).toHaveAttribute(
      "href",
      "/grammar/lesson/GR-2-04",
    );
    expect(within(rows[3] as HTMLElement).getByText(gr("reason.UNKNOWN"))).toBeVisible();
    expect(screen.queryByText("SOMETHING_NEW")).not.toBeInTheDocument();
    expect(
      screen.getByText(gr("today.resume", { title: "Topic GR-2-04", step: 2, total: 5 })),
    ).toBeVisible();
    expect(screen.getByRole("link", { name: gr("today.continue") })).toHaveAttribute(
      "href",
      "/grammar/lesson/GR-2-04",
    );
  });

  test("f08_r01_today_states", async () => {
    const empty = signedIn();
    const first = open("/grammar/today", empty);
    expect(await screen.findByText(gr("today.empty"))).toBeVisible();
    expect(screen.getByRole("link", { name: gr("today.toMap") })).toHaveAttribute(
      "href",
      "/grammar/topics",
    );
    first.unmount();

    const failing = signedIn();
    failing.script("GET /api/v1/grammar/today", {
      status: 500,
      code: "INTERNAL",
      traceId: "trace-9",
    });
    open("/grammar/today", failing);
    expect(await screen.findByText(/trace-9/)).toBeVisible();
    failing.grammar.today = { items: [makeToday("GR-2-04")], resume: null };
    screen.getByRole("button", { name: /try again/i }).click();
    expect(await screen.findByRole("heading", { name: "Topic GR-2-04" })).toBeVisible();
  });

  test("f08_r01_today_offline_keeps_the_loaded_list_and_shows_the_banner", async () => {
    const gateway = signedIn();
    gateway.grammar.today = { items: [makeToday("GR-2-04")], resume: null };
    open("/grammar/today", gateway);
    expect(await screen.findByRole("heading", { name: "Topic GR-2-04" })).toBeVisible();
    Object.defineProperty(navigator, "onLine", { configurable: true, value: false });
    window.dispatchEvent(new Event("offline"));
    expect(await screen.findByText(gr("offline"))).toBeVisible();
    expect(screen.getByRole("heading", { name: "Topic GR-2-04" })).toBeVisible();
    Object.defineProperty(navigator, "onLine", { configurable: true, value: true });
    window.dispatchEvent(new Event("online"));
  });

  test("f08_r01_the_tab_names_come_in_both_languages_and_an_unknown_tab_is_not_found", async () => {
    const gateway = signedIn();
    const first = open("/grammar/today", gateway, "vi");
    expect(await screen.findByRole("tab", { name: grVi("tab.mine") })).toBeVisible();
    first.unmount();
    open("/grammar/elsewhere", gateway);
    expect(await screen.findByRole("heading", { level: 1 })).toBeVisible();
    expect(screen.queryByRole("tab")).not.toBeInTheDocument();
  });

  test("f08_r01_every_screen_has_no_accessibility_violation_today_topics_mine_lookup", async () => {
    const gateway = signedIn();
    gateway.grammar.today = {
      items: [
        makeToday("GR-2-04", "repeated_error", {
          reason: { code: "REPEATED_ERROR", params: { count: 2, days: 3, error_code: "ART-01" } },
        }),
      ],
      resume: null,
    };
    gateway.grammar.topics = [makeTopic("GR-1-01"), makeTopic("GR-2-04", { available: false })];
    for (const language of ["en", "vi"] as const) {
      for (const tab of ["today", "topics", "mine", "lookup"]) {
        const view = open(`/grammar/${tab}`, gateway, language);
        await screen.findByRole("tabpanel");
        await screen.findByRole("tabpanel").then(() => new Promise((r) => setTimeout(r, 20)));
        expect(await violationsIn(view.container)).toEqual([]);
        view.unmount();
      }
    }
  });
});
