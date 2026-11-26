import { readFileSync } from "node:fs";
import { runInThisContext } from "node:vm";
import { QueryClient } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createMemoryRouter } from "react-router";
import { expect, test } from "vitest";

import { createApiClient } from "../api/client";
import type { Me } from "../api/client";
import { ME_KEY } from "../api/session";
import { i18n } from "../i18n/setup";
import { FakeGateway, DEFAULT_ME } from "../test/fake-gateway";
import { renderApp } from "../test/render-app";
import { viText } from "../test/vi";
import { App } from "./App";
import { AppShell } from "./AppShell";
import { AuthLayout } from "./AuthLayout";
import { PREFERENCES_KEY, readPreferences } from "./preferences";

const EN_ME: Me = { ...DEFAULT_ME, locale: "en" };
const VI_ME: Me = { ...DEFAULT_ME, locale: "vi" };
const signedIn = (me = VI_ME) => new FakeGateway({ signedIn: true, me });
const patches = (gateway: FakeGateway) => gateway.calls.filter((call) => call.method === "PATCH");
const record = () => readPreferences(localStorage);

async function pageAt(path: string, gateway: FakeGateway = signedIn(), language?: "vi" | "en") {
  const view = renderApp({ path, gateway, ...(language === undefined ? {} : { language }) });
  await screen.findByRole("heading", { level: 1 });
  return view;
}

test("f10_r13_switches_are_on_every_page_except_exam", async () => {
  for (const path of ["/", "/practice", "/account", "/dev/components", "/nowhere"]) {
    const view = await pageAt(path, signedIn(EN_ME), "en");
    expect(screen.getByRole("group", { name: "Language" })).toBeInTheDocument();
    expect(
      screen.getByRole("radio", { name: viText("preferences.languageVi", "app") }),
    ).toHaveAccessibleName();
    expect(screen.getByText("VI")).toBeInTheDocument();
    expect(screen.getByText("EN")).toBeInTheDocument();
    const theme = screen.getByRole("group", { name: "Theme" });
    expect(within(theme).getAllByRole("radio")).toHaveLength(3);
    view.unmount();
  }
  const login = await pageAt("/login", new FakeGateway({ signedIn: false }), "en");
  expect(screen.getByRole("group", { name: "Language" })).toBeInTheDocument();
  expect(screen.getByRole("group", { name: "Theme" })).toBeInTheDocument();
  login.unmount();

  for (const layout of [<AppShell key="s" />, <AuthLayout key="a" />]) {
    const router = createMemoryRouter(
      [
        {
          element: layout,
          children: [
            { path: "/exam", handle: { hidePreferenceSwitches: true }, element: <h1>Exam</h1> },
            { path: "/other", element: <h1>Other</h1> },
          ],
        },
      ],
      { initialEntries: ["/exam"] },
    );
    const view = renderApp({ router, gateway: new FakeGateway({ signedIn: false }) });
    await screen.findByRole("heading", { name: "Exam" });
    expect(screen.queryByRole("group", { name: "Language" })).not.toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Theme" })).not.toBeInTheDocument();
    await router.navigate("/other");
    await screen.findByRole("heading", { name: "Other" });
    expect(screen.getByRole("group", { name: "Language" })).toBeInTheDocument();
    view.unmount();
  }
});

test("f10_r13_language_switch_changes_text_at_once", async () => {
  const user = userEvent.setup();
  const gateway = signedIn(VI_ME);
  await pageAt("/", gateway, "vi");
  expect(screen.getByRole("link", { name: viText("menu.account", "app") })).toBeInTheDocument();
  const header = document.querySelector("header");

  await user.click(screen.getByRole("radio", { name: "English" }));
  expect(await screen.findByRole("link", { name: "Account" })).toBeInTheDocument();
  expect(document.documentElement.lang).toBe("en");
  expect(record().language).toBe("en");
  expect(document.querySelector("header")).toBe(header);
  expect(document.title).toMatch(/Home/);

  const english = screen.getByRole("radio", { name: "English" });
  for (let steps = 0; steps < 20 && document.activeElement !== english; steps += 1) {
    await user.tab();
  }
  expect(english).toHaveFocus();
  await user.keyboard("{ArrowLeft}");
  expect(
    await screen.findByRole("link", { name: viText("menu.account", "app") }),
  ).toBeInTheDocument();
  expect(record().language).toBe("vi");
});

test("f10_r13_theme_switch_sets_attribute_and_remembers", async () => {
  const user = userEvent.setup();
  await pageAt("/", signedIn(EN_ME), "en");
  const theme = within(screen.getByRole("group", { name: "Theme" }));
  await user.click(theme.getByRole("radio", { name: "Dark" }));
  expect(document.documentElement.dataset["theme"]).toBe("dark");
  expect(record().theme).toBe("dark");
  await user.click(theme.getByRole("radio", { name: "Light" }));
  expect(document.documentElement.dataset["theme"]).toBe("light");
  expect(record().theme).toBe("light");
  await user.click(theme.getByRole("radio", { name: "Follow the device" }));
  expect(document.documentElement.dataset["theme"]).toBeUndefined();
  expect(record().theme).toBe("system");
});

test("f10_r13_reload_keeps_dark_and_en_without_a_white_frame", async () => {
  const user = userEvent.setup();
  const first = await pageAt("/", signedIn(EN_ME), "vi");
  await user.click(screen.getByRole("radio", { name: viText("preferences.themeDark", "app") }));
  await user.click(screen.getByRole("radio", { name: "English" }));
  first.unmount();
  document.documentElement.removeAttribute("data-theme");
  document.documentElement.lang = "vi";
  void i18n.changeLanguage("vi");

  runInThisContext(readFileSync("public/prefs-init.js", "utf8"));
  const seen: (string | null)[] = [document.documentElement.getAttribute("data-theme")];
  const observer = new MutationObserver(() => {
    seen.push(document.documentElement.getAttribute("data-theme"));
  });
  observer.observe(document.documentElement, { attributes: true });

  const gateway = signedIn(EN_ME);
  let firstHeader = "";
  const router = createMemoryRouter(
    [{ element: <AppShell />, children: [{ path: "/", element: <h1>Home</h1> }] }],
    { initialEntries: ["/"] },
  );
  const probe = new MutationObserver(() => {
    firstHeader ||= document.querySelector("header")?.textContent ?? "";
  });
  probe.observe(document.body, { childList: true, subtree: true });
  const langAtMount = document.documentElement.lang;
  renderApp({ router, gateway });
  await screen.findByRole("heading", { name: "Home" });
  await Promise.resolve();
  observer.disconnect();
  probe.disconnect();

  expect(langAtMount).toBe("en");
  expect(document.documentElement.lang).toBe("en");
  expect(seen.every((value) => value === "dark")).toBe(true);
  expect(firstHeader).toContain("Account");
});

test("f10_r13_account_language_saved_with_idempotency_key", async () => {
  const user = userEvent.setup();
  const gateway = signedIn(VI_ME);
  const { queryClient } = await pageAt("/", gateway, "vi");
  await user.click(screen.getByRole("radio", { name: "English" }));
  await waitFor(() => {
    expect(patches(gateway)).toHaveLength(1);
  });
  const call = patches(gateway)[0];
  expect(call?.path).toBe("/api/v1/me");
  expect(call?.body).toEqual({ locale: "en" });
  expect(call?.key).toMatch(/^[0-9a-f-]{36}$/);
  expect(call?.headers.get("X-Requested-With")).toBe("ielts-web");
  await waitFor(() => {
    expect((queryClient.getQueryData(ME_KEY) as { locale: string }).locale).toBe("en");
  });
});

test("f10_r13_account_language_is_applied_on_a_new_device", async () => {
  const gateway = signedIn(EN_ME);
  renderApp({ path: "/", gateway, language: "vi" });
  expect(await screen.findByRole("link", { name: "Account" })).toBeInTheDocument();
  expect(record().language).toBe("en");
  expect(patches(gateway)).toHaveLength(0);
});

test("f10_r13_choice_made_before_sign_in_wins", async () => {
  const user = userEvent.setup();
  const gateway = new FakeGateway({ signedIn: false, me: VI_ME });
  renderApp({ path: "/login", gateway, language: "vi" });
  await user.click(await screen.findByRole("radio", { name: "English" }));
  const email = await screen.findByLabelText("Email");
  await user.type(email, "me@example.test");
  await user.click(screen.getByRole("button", { name: /send|code/i }));
  const code = await screen.findByLabelText(/code/i);
  await user.type(code, "123456");
  await user.click(screen.getByRole("button", { name: /sign in|verify|confirm/i }));
  await waitFor(() => {
    expect(patches(gateway)).toHaveLength(1);
  });
  expect(patches(gateway)[0]?.body).toEqual({ locale: "en" });
  expect(document.documentElement.lang).toBe("en");
});

test("f10_r13_failed_save_keeps_the_choice_and_tells_the_user", async () => {
  for (const outcome of [{ status: 503, code: "SERVICE_UNAVAILABLE" }, "network"] as const) {
    const user = userEvent.setup();
    const gateway = signedIn(VI_ME);
    gateway.script("PATCH /api/v1/me", outcome);
    const view = await pageAt("/", gateway, "vi");
    await user.click(screen.getByRole("radio", { name: "English" }));
    expect(
      await screen.findByText("Saved on this device only; it could not be saved to your account."),
    ).toBeInTheDocument();
    expect(record().language).toBe("en");
    expect(document.documentElement.lang).toBe("en");
    expect(patches(gateway)).toHaveLength(1);
    expect(
      screen.getAllByText("Saved on this device only; it could not be saved to your account."),
    ).toHaveLength(1);
    view.unmount();
    localStorage.clear();
  }
});

test("f10_r13_last_click_wins_when_responses_cross", async () => {
  const user = userEvent.setup();
  const gateway = signedIn(VI_ME);
  gateway.delayNext("PATCH /api/v1/me", 120, 0);
  const { queryClient } = await pageAt("/", gateway, "vi");
  await user.click(screen.getByRole("radio", { name: "English" }));
  await user.click(screen.getByRole("radio", { name: viText("preferences.languageVi", "app") }));
  await waitFor(() => {
    expect(patches(gateway)).toHaveLength(2);
  });
  await new Promise((resolve) => setTimeout(resolve, 250));
  expect(patches(gateway).map((call) => (call.body as { locale: string }).locale)).toEqual([
    "en",
    "vi",
  ]);
  expect(document.documentElement.lang).toBe("vi");
  expect(record().language).toBe("vi");
  expect((queryClient.getQueryData(ME_KEY) as { locale: string }).locale).toBe("vi");
});

test("f10_r13_signed_out_sends_nothing", async () => {
  const user = userEvent.setup();
  const gateway = new FakeGateway({ signedIn: false });
  renderApp({ path: "/login", gateway, language: "vi" });
  await screen.findByRole("heading", { level: 1 });
  await user.click(screen.getByRole("radio", { name: "English" }));
  await user.click(screen.getByRole("radio", { name: "Dark" }));
  expect(
    gateway.calls.filter((call) => call.path === "/api/v1/me" && call.method !== "GET"),
  ).toEqual([]);
  expect(patches(gateway)).toHaveLength(0);
});

test("f10_r13_preview_parameters_are_not_remembered", async () => {
  const gateway = new FakeGateway({ signedIn: false });
  renderApp({ path: "/dev/components?lang=en&theme=dark", gateway, language: "vi" });
  await screen.findByRole("heading", { level: 1, name: "Components" });
  expect(document.documentElement.dataset["theme"]).toBe("dark");
  expect(document.documentElement.lang).toBe("en");
  expect(localStorage.getItem(PREFERENCES_KEY)).toBeNull();
  expect(gateway.calls).toHaveLength(0);
});

test("f10_r13_app_without_props_reads_the_device_record", () => {
  localStorage.setItem(PREFERENCES_KEY, '{"language":"en","theme":"dark"}');
  const gateway = new FakeGateway({ signedIn: false });
  const router = createMemoryRouter([{ path: "/", element: <h1>x</h1> }]);
  render(
    <App
      router={router}
      queryClient={new QueryClient()}
      client={(onSessionLost) =>
        createApiClient({
          fetch: gateway.fetch,
          baseUrl: "http://gateway.test",
          appVersion: "t",
          onSessionLost,
        })
      }
    />,
  );
  expect(document.documentElement.dataset["theme"]).toBe("dark");
});
