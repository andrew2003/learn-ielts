import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test } from "vitest";

import "../../../test/idb";
import { violationsIn } from "../../../test/a11y";
import { FakeGateway } from "../../../test/fake-gateway";
import { renderApp } from "../../../test/render-app";
import { i18n } from "../../../i18n/setup";
import { dictationPath, sentenceToolPath, shadowingPath } from "../routes";

const en = i18n.getFixedT("en", "listening");
const enApp = i18n.getFixedT("en", "app");
const enLib = i18n.getFixedT("en", "library");

const SECTION_A = "0192f2a0-0000-7000-8000-0000000000a1";
const SECTION_B = "0192f2a0-0000-7000-8000-0000000000a2";

function section(id: string, extra: Record<string, unknown> = {}) {
  return {
    sections: [
      { id, skill: "listening", complete: true, exam_allowed: true, reasons: [], ...extra },
    ],
  } as never;
}

function withTests(count = 2) {
  const gateway = new FakeGateway({ signedIn: true });
  const ids = [SECTION_A, SECTION_B];
  for (let at = 0; at < count; at += 1) {
    gateway.content.addTest(
      gateway.me.id,
      { title: `Cambridge ${String(at + 1)}` },
      section(ids[at] ?? SECTION_A),
    );
  }
  return gateway;
}

const tab = (name: string) => screen.findByRole("tab", { name });

afterEach(() => {
  cleanup();
});

describe("tabs", () => {
  test("f03_r02_tabs_are_routes_and_keyboard_operable", async () => {
    const user = userEvent.setup();
    const view = renderApp({ gateway: withTests(), path: "/listening", language: "en" });
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/listening/learn");
    });
    expect(await screen.findAllByRole("tab")).toHaveLength(4);
    const learn = await tab(en("page.tab.learn"));
    expect(learn).toHaveAttribute("aria-selected", "true");
    learn.focus();
    await user.keyboard("{ArrowRight}");
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/listening/practice");
    });
    expect(await tab(en("page.tab.practice"))).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowRight}{ArrowRight}");
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/listening/history");
    });
    cleanup();
    renderApp({ gateway: withTests(), path: "/listening/exam", language: "en" });
    expect(await tab(en("page.tab.exam"))).toHaveAttribute("aria-selected", "true");
    expect(
      screen.getByRole("heading", { level: 1, name: enApp("menu.listening") }),
    ).toBeInTheDocument();
  });

  test("f03_r02_empty_listening_leads_to_the_first_import", async () => {
    const user = userEvent.setup();
    const view = renderApp({
      gateway: new FakeGateway({ signedIn: true }),
      path: "/listening/learn",
      language: "en",
    });
    for (const name of ["learn", "practice", "exam"] as const) {
      await user.click(await tab(en(`page.tab.${name}`)));
      expect(await screen.findByText(en("page.empty"))).toBeInTheDocument();
      const link = screen.getByRole("link", { name: en("page.import") });
      expect(link).toHaveAttribute("href", "/import");
      expect(
        within(screen.getByRole("main")).getAllByRole("link", { name: en("page.import") }),
      ).toHaveLength(1);
    }
    await user.click(await tab(en("page.tab.history")));
    expect(await screen.findByText(en("history.soon"))).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: en("page.import") })).toBeNull();
    await user.click(await tab(en("page.tab.learn")));
    await screen.findByText(en("page.empty"));
    const importLink = screen.getByRole("link", { name: en("page.import") });
    for (let at = 0; at < 10 && document.activeElement !== importLink; at += 1) {
      await user.tab();
    }
    expect(importLink).toHaveFocus();
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(view.router.state.location.pathname).toBe("/import");
    });
  });

  test("f03_r02_learn_tab_lists_sections_with_three_tools", async () => {
    renderApp({ gateway: withTests(), path: "/listening/learn", language: "en" });
    const list = await screen.findByRole("list", { name: en("page.list") });
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    for (const [at, id] of [SECTION_A, SECTION_B].entries()) {
      const links = within(items[at] ?? list).getAllByRole("link");
      expect(links.map((link) => link.getAttribute("href"))).toEqual([
        sentenceToolPath(id),
        dictationPath(id),
        shadowingPath(id),
      ]);
    }
    expect(
      within(items[0] ?? list).getByRole("heading", { name: "Cambridge 1" }),
    ).toBeInTheDocument();
    for (const href of [
      sentenceToolPath(SECTION_A),
      dictationPath(SECTION_A),
      shadowingPath(SECTION_A),
    ]) {
      cleanup();
      const withTranscript = withTests();
      withTranscript.learning.transcript = {
        section_id: SECTION_A,
        audio: [],
        sentences: [],
      };
      const rendered = renderApp({ gateway: withTranscript, path: href, language: "en" });
      await screen.findByRole("heading", { level: 1 });
      expect(screen.queryByText(enApp("notFound.message"))).toBeNull();
      expect(rendered.router.state.location.pathname).toBe(href.split("?")[0]);
    }
  });

  test("f03_r02_practice_tab_has_the_practice_button_and_exam_tab_reuses_the_exam_start", async () => {
    const user = userEvent.setup();
    const gateway = withTests(1);
    const view = renderApp({ gateway, path: "/listening/practice", language: "en" });
    expect(
      await screen.findByRole("button", { name: enLib("sections.practice") }),
    ).toBeInTheDocument();
    await user.click(await tab(en("page.tab.exam")));
    await user.click(await screen.findByRole("button", { name: enLib("sections.exam") }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: enLib("start.confirm") }));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toMatch(/^\/exam\//);
    });
    const created = gateway.calls.filter(
      (c) => `${c.method} ${c.path}` === "POST /api/v1/attempts",
    );
    expect(created).toHaveLength(1);
    expect(created[0]?.body).toMatchObject({
      mode: "exam",
      target: { type: "section", id: SECTION_A },
    });
  });

  test("f03_r02_exam_tab_shows_the_refusal_reasons", async () => {
    const gateway = new FakeGateway({ signedIn: true });
    gateway.content.addTest(
      gateway.me.id,
      { title: "Locked" },
      section(SECTION_A, { exam_allowed: false, reasons: ["MISSING_AUDIO"], complete: false }),
    );
    renderApp({ gateway, path: "/listening/exam", language: "en" });
    expect(await screen.findByText(enLib("reason.MISSING_AUDIO"))).toBeInTheDocument();
    expect(screen.getByText(en("page.incomplete"))).toBeInTheDocument();
  });

  test("f03_r04_ai_lessons_carry_their_label_in_every_tab", async () => {
    const user = userEvent.setup();
    const gateway = new FakeGateway({ signedIn: true });
    gateway.content.addTest(
      gateway.me.id,
      { title: "Booking a room", source: "ai_made" },
      section(SECTION_A),
    );
    gateway.content.addTest(gateway.me.id, { title: "Cambridge 1" }, section(SECTION_B));
    renderApp({ gateway, path: "/listening/learn", language: "en" });
    for (const name of [en("page.tab.learn"), en("page.tab.practice"), en("page.tab.exam")]) {
      await user.click(await tab(name));
      const list = await screen.findByRole("list", { name: en("page.list") });
      const card = (title: string) =>
        within(list).getByRole("heading", { name: title }).closest("li") as HTMLElement;
      expect(within(card("Booking a room")).getAllByText(enLib("source.ai_made"))).toHaveLength(1);
      expect(within(card("Cambridge 1")).queryByText(enLib("source.ai_made"))).toBeNull();
    }
  });

  test("f03_r02_page_states_error_loading_offline_and_axe", async () => {
    const gateway = withTests();
    gateway.delayMs = 30;
    const view = renderApp({ gateway, path: "/listening/learn", language: "en" });
    expect(await violationsIn(view.container)).toEqual([]);
    await screen.findByRole("list", { name: en("page.list") });
    expect(await violationsIn(view.container)).toEqual([]);
    cleanup();
    const offline = withTests();
    offline.offline = true;
    renderApp({ gateway: offline, path: "/listening/learn", language: "en" });
    expect(await screen.findByText(enApp("states.networkTitle"))).toBeInTheDocument();
    cleanup();
    for (const path of ["/listening/practice", "/listening/exam", "/listening/history"]) {
      const view2 = renderApp({ gateway: withTests(), path, language: "en", theme: "dark" });
      await screen.findByRole("tab", { selected: true });
      await waitFor(async () => {
        expect(await violationsIn(view2.container)).toEqual([]);
      });
      cleanup();
    }
  });
});

describe("menu", () => {
  test("f03_r02_nav_item_is_available", async () => {
    renderApp({ gateway: withTests(), path: "/library", language: "en" });
    const desktop = await screen.findByRole("navigation", { name: enApp("nav.main") });
    const listening = within(desktop).getByRole("link", {
      name: new RegExp(enApp("menu.listening")),
    });
    expect(listening).toHaveAttribute("href", "/listening");
    expect(within(listening).queryByText(enApp("soon.badge"))).toBeNull();
    for (const label of ["menu.reading", "menu.writing", "menu.speaking"] as const) {
      const link = within(desktop).getByRole("link", { name: new RegExp(enApp(label)) });
      expect(within(link).getByText(enApp("soon.badge"))).toBeInTheDocument();
    }
  });

  test("f03_r02_the_menu_marks_the_listening_item_on_its_sub_pages", async () => {
    renderApp({ gateway: withTests(), path: "/listening/practice", language: "en" });
    const desktop = await screen.findByRole("navigation", { name: enApp("nav.main") });
    const listening = within(desktop).getByRole("link", {
      name: new RegExp(enApp("menu.listening")),
    });
    expect(listening).toHaveAttribute("aria-current", "page");
  });

  test("f03_r02_the_practice_page_links_to_listening", async () => {
    renderApp({ gateway: withTests(), path: "/practice", language: "en" });
    const link = await screen.findByRole("link", {
      name: new RegExp(`${enApp("menu.listening")}$`),
    });
    expect(link).toHaveAttribute("href", "/listening");
    expect(within(link).queryByText(enApp("soon.badge"))).toBeNull();
  });
});
