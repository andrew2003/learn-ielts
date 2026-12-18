import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { makeToday, makeTopic } from "../../test/fake-grammar";
import { gr, open, signedIn } from "./harness";

afterEach(() => {
  vi.useRealTimers();
});

function mapGateway() {
  const gateway = signedIn();
  gateway.grammar.topics = [
    makeTopic("GR-1-01", { mastery: "good_at_exercises", error_codes: ["SVA-01"] }),
    makeTopic("GR-1-02", { mastery: "learning", next_review_at: "2020-01-02T10:00:00Z" }),
    makeTopic("GR-2-01", { available: false, error_codes: ["ART-01"] }),
    makeTopic("GR-2-04", { title: { vi: "Mao tu", en: "Articles" }, error_codes: ["ART-01"] }),
    makeTopic("GR-3-01"),
    makeTopic("GR-3-02"),
    makeTopic("GR-4-01"),
    makeTopic("GR-4-02", { mastery: "usable" }),
  ];
  return gateway;
}

describe("topics", () => {
  test("f08_r03_topics_are_grouped_by_level_and_show_mastery", async () => {
    open("/grammar/topics", mapGateway());
    await screen.findByText("Topic GR-1-01");
    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(headings).toEqual([1, 2, 3, 4].map((level) => gr(`topics.level.${String(level)}`)));
    expect(screen.getByText(gr("topics.ready", { ready: 7, total: 8 }))).toBeVisible();
    for (const level of ["good_at_exercises", "learning", "usable", "not_started"]) {
      expect(screen.getAllByText(gr(`mastery.${level}`)).length).toBeGreaterThan(0);
    }
    expect(screen.getByText(gr("mastery.usableNote"))).toBeVisible();

    const preparing = screen.getByText("Topic GR-2-01");
    expect(preparing).toHaveAttribute("aria-disabled", "true");
    expect(preparing.closest("a")).toBeNull();
    expect(
      within(preparing.closest("li") as HTMLElement).getByText(gr("topics.preparing")),
    ).toBeVisible();
    expect(screen.getByRole("link", { name: "Articles" })).toHaveAttribute(
      "href",
      "/grammar/lesson/GR-2-04",
    );

    const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" }).format(
      new Date("2020-01-02T10:00:00Z"),
    );
    expect(screen.getByText(gr("topics.nextReview", { date }))).toBeVisible();
    expect(screen.getByRole("link", { name: /Review/ })).toHaveAttribute(
      "href",
      "/grammar/review/GR-1-02",
    );
  });

  test("f08_r03_no_topics_shows_an_empty_state_with_a_way_forward", async () => {
    const gateway = signedIn();
    gateway.grammar.topics = [];
    open("/grammar/topics", gateway);
    expect(await screen.findByText(gr("topics.empty"))).toBeVisible();
    expect(screen.getByRole("link", { name: gr("topics.toToday") })).toHaveAttribute(
      "href",
      "/grammar/today",
    );
    expect(screen.queryByRole("radio", { name: gr("topics.mode.map") })).not.toBeInTheDocument();
    expect(screen.queryByText(gr("topics.ready", { ready: 0, total: 0 }))).not.toBeInTheDocument();
  });

  test("f08_r02_the_order_can_be_changed_without_dragging", async () => {
    const user = userEvent.setup();
    const gateway = mapGateway();
    open("/grammar/topics", gateway);
    await screen.findByText("Topic GR-1-01");

    await user.click(screen.getByRole("radio", { name: gr("topics.mode.errors_first") }));
    await waitFor(() => {
      expect(gateway.grammar.orders).toEqual([{ mode: "errors_first" }]);
    });

    await user.click(screen.getByRole("radio", { name: gr("topics.mode.custom") }));
    expect(
      screen.queryByRole("button", { name: gr("topics.up", { title: "Topic GR-1-01" }) }),
    ).toBeDisabled();
    await user.click(
      screen.getByRole("button", { name: gr("topics.down", { title: "Topic GR-1-01" }) }),
    );
    await user.click(
      screen.getByRole("button", { name: gr("topics.up", { title: "Topic GR-4-02" }) }),
    );
    const rows = () =>
      [...document.querySelectorAll(".grammar-topic")].map((row) => row.textContent.slice(0, 7));
    expect(rows()).toEqual([
      "GR-1-02",
      "GR-1-01",
      "GR-2-01",
      "GR-2-04",
      "GR-3-01",
      "GR-3-02",
      "GR-4-02",
      "GR-4-01",
    ]);
    gateway.grammar.refuseOrder = true;
    await user.click(screen.getByRole("button", { name: gr("topics.save") }));
    await waitFor(() => {
      expect(document.querySelector(".ui-notice--error")).not.toBeNull();
    });
    expect(rows()[0]).toBe("GR-1-02");

    await user.click(screen.getByRole("button", { name: gr("topics.save") }));
    await waitFor(() => {
      expect(gateway.grammar.orders.at(-1)).toEqual({
        mode: "custom",
        topic_codes: [
          "GR-1-02",
          "GR-1-01",
          "GR-2-01",
          "GR-2-04",
          "GR-3-01",
          "GR-3-02",
          "GR-4-02",
          "GR-4-01",
        ],
      });
    });
    expect(rows()[0]).toBe("GR-1-02");
    expect(screen.getByRole("radio", { name: gr("topics.mode.custom") })).toBeChecked();
  });
});

describe("my errors", () => {
  test("f08_r03_my_errors_shows_repeated_errors_and_the_error_book_link", async () => {
    const gateway = signedIn();
    gateway.grammar.today = {
      items: [
        makeToday("GR-2-04", "repeated_error", {
          reason: { code: "REPEATED_ERROR", params: { count: 4, days: 6, error_code: "ART-01" } },
        }),
        makeToday("GR-1-01", "new_lesson"),
      ],
      resume: null,
    };
    const first = open("/grammar/mine", gateway);
    expect(await screen.findByText("ART-01")).toBeVisible();
    expect(screen.getByText(gr("mine.times", { count: 4, days: 6 }))).toBeVisible();
    expect(screen.getAllByRole("link", { name: /Study/ })).toHaveLength(1);
    expect(screen.getByRole("link", { name: gr("mine.errorBook") })).toHaveAttribute(
      "href",
      "/error-book",
    );
    first.unmount();

    const empty = signedIn();
    open("/grammar/mine", empty);
    expect(await screen.findByText(gr("mine.empty"))).toBeVisible();
    expect(screen.getByRole("link", { name: gr("mine.errorBook") })).toBeVisible();
  });
});

describe("lookup", () => {
  test("f08_r02_lookup_by_error_code_and_keyword", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const gateway = mapGateway();
    open("/grammar/lookup", gateway);
    const field = await screen.findByRole("searchbox", { name: gr("lookup.label") });
    await user.type(field, "   ");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    expect(gateway.grammar.searches).toEqual([]);

    await user.type(field, "art-01");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(gateway.grammar.searches).toEqual([]);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(gateway.grammar.searches).toEqual(["art-01"]);
    expect(await screen.findAllByText(gr("lookup.errorCode", { code: "ART-01" }))).toHaveLength(2);
    const rows = within(screen.getByRole("tabpanel")).getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    expect(within(rows[0] as HTMLElement).getByText(gr("topics.preparing"))).toBeVisible();
    expect(screen.getByRole("link", { name: "Articles" })).toBeVisible();

    await user.clear(field);
    await user.type(field, "articles");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    expect(await screen.findByText(gr("lookup.keyword"))).toBeVisible();

    await user.clear(field);
    await user.type(field, "zzz");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    expect(await screen.findByText(gr("lookup.empty"))).toBeVisible();
  });

  test("f08_r02_a_slow_first_answer_never_replaces_a_newer_one", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const gateway = mapGateway();
    gateway.delayNext("GET /api/v1/grammar/search", 2000, 0);
    open("/grammar/lookup", gateway);
    const field = await screen.findByRole("searchbox");
    await user.type(field, "art-01");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    await user.clear(field);
    await user.type(field, "articles");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    expect(await screen.findByText(gr("lookup.keyword"))).toBeVisible();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3000);
    });
    expect(screen.getByText(gr("lookup.keyword"))).toBeVisible();
    expect(screen.queryByText(gr("lookup.errorCode", { code: "ART-01" }))).not.toBeInTheDocument();
  });

  test("f08_r02_the_query_is_in_the_url", async () => {
    const gateway = mapGateway();
    open("/grammar/lookup?q=articles", gateway);
    expect(await screen.findByText(gr("lookup.keyword"))).toBeVisible();
    expect(screen.getByRole("searchbox")).toHaveValue("articles");
    expect(gateway.grammar.searches).toEqual(["articles"]);
  });
});
