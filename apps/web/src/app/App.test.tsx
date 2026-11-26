import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";

import type { ReactNode } from "react";
import { render } from "@testing-library/react";
import { I18nextProvider } from "react-i18next";

import { i18n } from "../i18n/setup";
import { renderApp } from "../test/render-app";
import { viText } from "../test/vi";
import { DESKTOP_MENU, PHONE_BAR } from "./nav-config";
import { RouteErrorBoundary } from "./RouteErrorBoundary";

const EN_MENU = [
  "Home",
  "Listening",
  "Reading",
  "Writing",
  "Speaking",
  "Full test",
  "Vocabulary",
  "Grammar",
  "Error book",
  "Progress",
  "Library",
];

async function appAt(path: string, language: "en" | "vi" = "en") {
  const view = renderApp({ path, language });
  await screen.findByRole("heading", { level: 1 });
  return view;
}

test("f02_r01_shell_has_landmarks_skip_link_and_two_menus", async () => {
  const user = userEvent.setup();
  await appAt("/");

  expect(screen.getAllByRole("main")).toHaveLength(1);
  const navs = screen.getAllByRole("navigation");
  expect(navs).toHaveLength(2);
  const names = navs.map((nav) => nav.getAttribute("aria-label"));
  expect(new Set(names).size).toBe(2);

  await user.tab();
  expect(screen.getByRole("link", { name: "Skip to main content" })).toHaveFocus();

  const desktop = screen.getByRole("navigation", { name: "Main menu" });
  const labels = within(desktop)
    .getAllByRole("link")
    .map((link) => link.querySelector(".shell-link__label")?.textContent);
  expect(labels).toEqual(EN_MENU);
  expect(DESKTOP_MENU).toHaveLength(11);

  const bar = screen.getByRole("navigation", { name: "Quick menu" });
  expect(within(bar).getAllByRole("link")).toHaveLength(5);
  expect(PHONE_BAR.map((item) => item.path)).toEqual([
    "/",
    "/practice",
    "/vocabulary",
    "/error-book",
    "/more",
  ]);

  expect(within(desktop).getByRole("link", { name: /^Home/ })).toHaveAttribute(
    "aria-current",
    "page",
  );
  expect(
    within(desktop)
      .getAllByRole("link")
      .filter((l) => l.hasAttribute("aria-current")),
  ).toHaveLength(1);
  expect(
    within(bar)
      .getAllByRole("link")
      .filter((l) => l.hasAttribute("aria-current")),
  ).toHaveLength(1);
});

test("f02_r01_route_change_moves_focus_and_title", async () => {
  const user = userEvent.setup();
  await appAt("/");
  expect(document.title).toBe("Home · Learn IELTS");

  const desktop = screen.getByRole("navigation", { name: "Main menu" });
  await user.click(within(desktop).getByRole("link", { name: /Listening/ }));
  const heading = await screen.findByRole("heading", { level: 1, name: "Listening" });
  await waitFor(() => {
    expect(heading).toHaveFocus();
  });
  expect(document.title).toBe("Listening · Learn IELTS");
});

test("f02_r01_not_found_route_shows_message_and_link_home", async () => {
  const user = userEvent.setup();
  await appAt("/nothing-here");
  expect(screen.getByRole("heading", { level: 1, name: "Page not found" })).toBeInTheDocument();
  expect(screen.getByText("We could not find this page.")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Back to Home" }));
  expect(await screen.findByRole("heading", { level: 1, name: "Home" })).toBeInTheDocument();
});

test("f02_r01_soon_pages_show_one_action", async () => {
  const errors = vi.spyOn(console, "error").mockImplementation(() => undefined);
  await appAt("/listening");
  const main = screen.getByRole("main");
  expect(within(main).getAllByText("Soon").length).toBeGreaterThan(0);
  expect(within(main).getAllByRole("button")).toHaveLength(1);
  expect(within(main).getByRole("button", { name: "Back to Home" })).toBeInTheDocument();
  expect(errors).not.toHaveBeenCalled();
  errors.mockRestore();
});

test("f10_r11_language_switch_changes_all_text_and_html_lang", async () => {
  const user = userEvent.setup();
  await appAt("/dev/components");
  const desktop = () =>
    screen.getByRole("navigation", { name: new RegExp(`Main menu|${viText("nav.main", "app")}`) });
  expect(document.documentElement.lang).toBe("en");
  expect(within(desktop()).getByRole("link", { name: /Full test/ })).toBeInTheDocument();

  await user.selectOptions(screen.getByLabelText("Language"), "vi");
  await waitFor(() => {
    expect(document.documentElement.lang).toBe("vi");
  });
  expect(
    within(desktop()).getByRole("link", { name: new RegExp(viText("menu.exam", "app")) }),
  ).toBeInTheDocument();
  expect(
    screen.getByRole("heading", { level: 1, name: viText("title", "dev-components") }),
  ).toBeInTheDocument();
  expect(document.title).toBe(`${viText("title", "dev-components")} · Learn IELTS`);
  expect(document.body.textContent).not.toMatch(/\b(menu|states|page|soon)\.[a-zA-Z]+/);

  await user.selectOptions(screen.getByLabelText(viText("language", "dev-components")), "en");
  await waitFor(() => {
    expect(document.documentElement.lang).toBe("en");
  });
  expect(within(desktop()).getByRole("link", { name: /Full test/ })).toBeInTheDocument();
});

test("f13_r08_font_scale_and_theme_attributes", async () => {
  const user = userEvent.setup();
  await appAt("/dev/components");
  expect(document.documentElement.dataset["fontScale"]).toBe("100");
  expect(document.documentElement).not.toHaveAttribute("data-theme");

  await user.selectOptions(screen.getByLabelText("Text size"), "130");
  await user.selectOptions(screen.getByLabelText("Theme"), "dark");
  expect(document.documentElement.dataset["fontScale"]).toBe("130");
  expect(document.documentElement.dataset["theme"]).toBe("dark");

  await user.selectOptions(screen.getByLabelText("Theme"), "system");
  expect(document.documentElement).not.toHaveAttribute("data-theme");
});

test("f13_r08_route_error_boundary", async () => {
  const user = userEvent.setup();
  let shouldThrow = true;
  function Bomb(): ReactNode {
    if (shouldThrow) {
      throw new Error("boom");
    }
    return <p>recovered</p>;
  }
  const errors = vi.spyOn(console, "error").mockImplementation(() => undefined);
  render(
    <I18nextProvider i18n={i18n}>
      <nav aria-label="still here" />
      <RouteErrorBoundary>
        <Bomb />
      </RouteErrorBoundary>
    </I18nextProvider>,
  );
  expect(screen.getByRole("alert")).toHaveTextContent("Sorry, something went wrong on our side.");
  expect(screen.getByRole("navigation", { name: "still here" })).toBeInTheDocument();
  shouldThrow = false;
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(screen.getByText("recovered")).toBeInTheDocument();
  errors.mockRestore();
});

test("f13_r08_offline_banner_follows_online_events", async () => {
  await appAt("/");
  expect(screen.queryByText("You are offline.")).not.toBeInTheDocument();
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  act(() => {
    window.dispatchEvent(new Event("offline"));
  });
  expect(await screen.findByText("You are offline.")).toBeInTheDocument();
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
  act(() => {
    window.dispatchEvent(new Event("online"));
  });
  await waitFor(() => {
    expect(screen.queryByText("You are offline.")).not.toBeInTheDocument();
  });
  vi.restoreAllMocks();
});
