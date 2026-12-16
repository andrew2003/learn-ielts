import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import "../../../test/idb";
import { violationsIn } from "../../../test/a11y";
import { FakeGateway } from "../../../test/fake-gateway";
import { EXAMPLE_STATS } from "../../../test/fake-learning";
import { renderApp } from "../../../test/render-app";
import { setViewport } from "../../../test/viewport";
import { i18n } from "../../../i18n/setup";

const en = i18n.getFixedT("en", "errors");

const open = (path = "/error-book/trends", gateway = new FakeGateway({ signedIn: true })) =>
  renderApp({ gateway, path, language: "en" });

const queries = (gateway: FakeGateway) => gateway.learning.statsQueries;

beforeEach(() => {
  localStorage.clear();
  setViewport(1280);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("blocks", () => {
  test("f09_r12_trends_show_five_blocks_with_a_table_each", async () => {
    const view = open();
    const blocks = await screen.findAllByRole("figure");
    expect(blocks).toHaveLength(5);
    expect(screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent)).toEqual([
      en("trends.block.overview"),
      en("trends.block.skill"),
      en("trends.block.cause"),
      en("trends.block.type"),
      en("trends.block.timeline"),
    ]);
    for (const block of blocks) {
      const details = block.querySelector("details");
      expect(details).not.toBeNull();
      expect(within(block).getByRole("table", { hidden: true })).toBeInTheDocument();
    }
    const cause = screen.getByRole("figure", { name: en("trends.block.cause") });
    const table = within(cause).getByRole("table", { hidden: true });
    expect(within(table).getByText("12")).toBeInTheDocument();
    expect(within(table).getByText("40%")).toBeInTheDocument();
    expect(
      within(cause).getByText(en("trends.causeCount", { count: 12, percent: 40 })),
    ).toBeVisible();
    const overview = screen.getByRole("figure", { name: en("trends.block.overview") });
    expect(
      within(overview).getByText(en("trends.change.down", { amount: "10.0" }), { exact: false }),
    ).toBeVisible();
    expect(await violationsIn(view.container)).toEqual([]);
  });

  test("f09_r12_not_enough_data_and_null_rates_never_show_nan", async () => {
    const gateway = new FakeGateway({ signedIn: true });
    gateway.learning.stats = {
      ...EXAMPLE_STATS,
      enough_data: false,
      totals: { answered: 12, wrong: 3, rate_per_100: 25 },
    };
    open("/error-book/trends", gateway);
    expect(
      (await screen.findAllByText(en("trends.notEnough", { answered: 12, min: 30 }))).length,
    ).toBeGreaterThan(0);
    expect(screen.queryByText(/Against the last period/)).not.toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/NaN|Infinity|null|undefined/);
    cleanup();

    const second = new FakeGateway({ signedIn: true });
    second.learning.stats = { ...EXAMPLE_STATS, previous: null };
    open("/error-book/trends", second);
    expect(await screen.findByText(en("trends.noEarlier"), { exact: false })).toBeVisible();
    expect(screen.getAllByText(en("trends.noData")).length).toBeGreaterThan(0);
    expect(document.body.textContent).not.toMatch(/NaN|Infinity|null|undefined/);
  });

  test("f09_r12_an_empty_period_has_its_own_state", async () => {
    const gateway = new FakeGateway({ signedIn: true });
    gateway.learning.stats = {
      ...EXAMPLE_STATS,
      totals: { answered: 0, wrong: 0, rate_per_100: null },
      previous: null,
      timeline: [],
      by_cause: [],
      other_count: 0,
    };
    open("/error-book/trends", gateway);
    expect(await screen.findByText(en("trends.empty"))).toBeVisible();
  });

  test("f09_r12_a_failed_read_offers_retry", async () => {
    const user = userEvent.setup();
    const gateway = new FakeGateway({ signedIn: true });
    gateway.learning.fail("getErrorStats", { status: 500, code: "INTERNAL" });
    open("/error-book/trends", gateway);
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findAllByRole("figure")).toHaveLength(5);
  });

  test("f09_r12_the_five_blocks_fit_360_px_in_the_dark_theme", async () => {
    setViewport(360);
    const viGateway = new FakeGateway({ signedIn: true });
    viGateway.me = { ...viGateway.me, locale: "vi" };
    const view = renderApp({
      gateway: viGateway,
      path: "/error-book/trends",
      language: "vi",
      theme: "dark",
    });
    expect(await screen.findAllByRole("figure")).toHaveLength(5);
    expect(await violationsIn(view.container)).toEqual([]);
  });
});

describe("controls", () => {
  test("f09_r12_range_and_mode_are_in_the_url_and_refetch", async () => {
    const user = userEvent.setup();
    const gateway = new FakeGateway({ signedIn: true });
    const view = open("/error-book/trends", gateway);
    await screen.findAllByRole("figure");
    expect(queries(gateway).at(-1)).toBe("?range=30d&mode=all");
    await user.click(screen.getByRole("radio", { name: en("trends.rangeOption.7d") }));
    await waitFor(() => {
      expect(queries(gateway).at(-1)).toBe("?range=7d&mode=all");
    });
    expect(view.router.state.location.search).toContain("range=7d");
    await user.click(screen.getByRole("radio", { name: en("trends.modeOption.exam") }));
    await waitFor(() => {
      expect(queries(gateway).at(-1)).toBe("?range=7d&mode=exam");
    });
    await user.click(screen.getByRole("radio", { name: en("trends.modeOption.practice") }));
    await waitFor(() => {
      expect(queries(gateway).at(-1)).toBe("?range=7d&mode=practice");
    });
    cleanup();
    open("/error-book/trends?range=90d&mode=exam", gateway);
    await screen.findAllByRole("figure");
    expect(screen.getByRole("radio", { name: en("trends.rangeOption.90d") })).toBeChecked();
    expect(screen.getByRole("radio", { name: en("trends.modeOption.exam") })).toBeChecked();
  });

  test("f09_r12_arrow_keys_move_inside_the_range_group", async () => {
    const user = userEvent.setup();
    const gateway = new FakeGateway({ signedIn: true });
    open("/error-book/trends", gateway);
    await screen.findAllByRole("figure");
    screen.getByRole("radio", { name: en("trends.rangeOption.30d") }).focus();
    await user.keyboard("{ArrowRight}");
    await waitFor(() => {
      expect(queries(gateway).at(-1)).toBe("?range=90d&mode=all");
    });
  });

  test("f09_r12_a_bad_url_value_falls_back_to_the_default", async () => {
    const gateway = new FakeGateway({ signedIn: true });
    open("/error-book/trends?range=1y&mode=x", gateway);
    await screen.findAllByRole("figure");
    expect(queries(gateway).at(-1)).toBe("?range=30d&mode=all");
  });

  test("f09_r12_top_causes_open_the_filtered_list", async () => {
    const user = userEvent.setup();
    const gateway = new FakeGateway({ signedIn: true });
    const view = open("/error-book/trends", gateway);
    const block = await screen.findByRole("figure", { name: en("trends.block.cause") });
    expect(
      within(block).getByText(en("trends.otherCauses"), { selector: "span" }).closest("a"),
    ).toBeNull();
    await user.click(within(block).getByRole("link", { name: en("cause.SPELLING") }));
    await waitFor(() => {
      expect(view.router.state.location.pathname + view.router.state.location.search).toBe(
        "/error-book/all?cause=SPELLING",
      );
    });
    expect(await screen.findByLabelText(en("filter.cause"))).toHaveValue("SPELLING");
  });

  test("f09_r12_csv_button_downloads_the_file_and_print_calls_the_browser", async () => {
    const user = userEvent.setup();
    const blobs: Blob[] = [];
    URL.createObjectURL = vi.fn((blob: Blob) => {
      blobs.push(blob);
      return "blob:test";
    });
    URL.revokeObjectURL = vi.fn();
    const names: string[] = [];
    vi.spyOn(HTMLElement.prototype, "click").mockImplementation(function (this: HTMLElement) {
      names.push((this as HTMLAnchorElement).download);
    });
    const print = vi.fn();
    window.print = print;
    open();
    await screen.findAllByRole("figure");
    await user.click(screen.getByRole("button", { name: en("trends.csv") }));
    expect(names).toEqual(["error-stats-30d-all.csv"]);
    const text = await blobs[0]?.text();
    expect(
      text?.startsWith("block,key,answered,wrong,rate_per_100") || text?.includes("block,key"),
    ).toBe(true);
    await user.click(screen.getByRole("button", { name: en("trends.print") }));
    expect(print).toHaveBeenCalledTimes(1);
  });

  test("f09_r12_day_labels_do_not_shift_with_the_zone", async () => {
    const gateway = new FakeGateway({ signedIn: true });
    gateway.me = { ...gateway.me, tz: "Pacific/Auckland" };
    open("/error-book/trends", gateway);
    const block = await screen.findByRole("figure", { name: en("trends.block.timeline") });
    expect(within(block).getAllByText("Dec 14, 2026").length).toBeGreaterThan(0);
  });
});
