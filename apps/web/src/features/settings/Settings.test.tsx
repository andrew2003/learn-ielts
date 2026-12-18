import "../../test/idb";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test } from "vitest";

import { i18n } from "../../i18n/setup";
import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { makeLesson } from "../../test/fake-grammar";
import { renderApp } from "../../test/render-app";
import { openRoom } from "../../test/room-harness";
import { setViewport } from "../../test/viewport";
import { VIEW_KEY } from "../room/view-settings";
import { SETTINGS_KEY } from "./queries";

const st = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "settings")(key, values);

function served(): FakeGateway {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.identity.served = true;
  gateway.identity.profile = { ...gateway.identity.profile, onboarding_done: true };
  return gateway;
}

const html = () => document.documentElement;

function setOnline(value: boolean) {
  Object.defineProperty(navigator, "onLine", { configurable: true, value });
  window.dispatchEvent(new Event(value ? "online" : "offline"));
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  delete html().dataset["theme"];
  html().dataset["fontScale"] = "100";
});
afterEach(() => {
  setOnline(true);
});

describe("settings", () => {
  test("f10_r03_settings_changed_on_one_device_show_on_the_other", async () => {
    const user = userEvent.setup();
    const gateway = served();
    const a = renderApp({ path: "/settings", gateway });
    const b = renderApp({ path: "/settings", gateway });
    const inA = within(a.container);
    const inB = within(b.container);
    await inA.findByRole("radio", { name: "130%" });
    await inB.findByRole("radio", { name: "130%" });

    await user.click(inA.getByRole("radio", { name: "130%" }));
    await waitFor(() => {
      expect(gateway.identity.settings.font_scale).toBe(130);
    });
    expect(
      b.queryClient.getQueryData<{ data: { font_scale: number } }>(SETTINGS_KEY)?.data.font_scale,
    ).toBe(100);
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await waitFor(() => {
      expect(inB.getByRole("radio", { name: "130%" })).toBeChecked();
    });

    await user.click(inB.getByRole("radio", { name: "90%" }));
    await waitFor(() => {
      expect(gateway.identity.settings.font_scale).toBe(90);
    });
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await waitFor(() => {
      expect(inA.getByRole("radio", { name: "90%" })).toBeChecked();
    });
    expect(inB.getByRole("radio", { name: "90%" })).toBeChecked();
    expect(html().dataset["fontScale"]).toBe("90");
  });

  test("f10_r03_a_new_device_takes_the_account_values", async () => {
    const gateway = served();
    gateway.identity.settings = {
      ...gateway.identity.settings,
      theme: "dark",
      font_scale: 115,
      shortcuts: false,
    };
    renderApp({ path: "/", gateway });
    await waitFor(() => {
      expect(html().dataset["theme"]).toBe("dark");
    });
    expect(html().dataset["fontScale"]).toBe("115");
    expect(JSON.parse(localStorage.getItem("learn-ielts.prefs.v1") ?? "{}")).toMatchObject({
      theme: "dark",
      shortcuts: false,
    });
    expect(gateway.identity.settingsWrites).toEqual([]);
  });

  test("f10_r03_the_exam_room_font_size_is_never_saved", async () => {
    const gateway = served();
    gateway.identity.settings = { ...gateway.identity.settings, font_scale: 115 };
    localStorage.setItem(VIEW_KEY, JSON.stringify({ size: 130, contrast: "default" }));
    openRoom({ gateway, state: "listening", remainingMs: 1_800_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    await waitFor(() => {
      expect(html().dataset["fontScale"]).toBe("130");
    });
    expect(gateway.identity.settingsWrites).toEqual([]);
    expect(gateway.count("PATCH /api/v1/me/settings")).toBe(0);
  });

  test("f10_r08_each_setting_saves_one_field_and_rolls_back_on_failure", async () => {
    const user = userEvent.setup();
    const gateway = served();
    renderApp({ path: "/settings", gateway });
    await user.click(await screen.findByRole("radio", { name: st("explain.both") }));
    await screen.findByText(st("saved"));
    expect(gateway.identity.settingsWrites).toEqual([{ explain_lang: "both" }]);

    gateway.identity.settingsWriteStatus = 500;
    await user.click(screen.getByRole("radio", { name: "115%" }));
    expect(
      await screen.findByText(st("failed", { setting: st("fields.font_scale") })),
    ).toBeVisible();
    expect(screen.getByRole("radio", { name: "100%" })).toBeChecked();
    expect(html().dataset["fontScale"]).toBe("100");
    expect(gateway.identity.settings.font_scale).toBe(100);

    gateway.identity.settingsWriteStatus = 422;
    await user.selectOptions(screen.getByLabelText(st("fields.diagnose_limit")), "9");
    expect(
      await screen.findByText(st("failed", { setting: st("fields.diagnose_limit") })),
    ).toBeVisible();
    expect(screen.getByLabelText(st("fields.diagnose_limit"))).toHaveValue("5");

    gateway.identity.settingsWriteStatus = null;
    await user.selectOptions(screen.getByLabelText(st("fields.diagnose_limit")), "9");
    await waitFor(() => {
      expect(gateway.identity.settings.diagnose_limit).toBe(9);
    });
    expect(gateway.identity.settingsWrites.at(-1)).toEqual({ diagnose_limit: 9 });
  });

  test("f10_r08_offline_disables_the_controls_and_keeps_the_values", async () => {
    const gateway = served();
    gateway.identity.settings = { ...gateway.identity.settings, diagnose_limit: 12 };
    renderApp({ path: "/settings", gateway });
    await screen.findByLabelText(st("fields.diagnose_limit"));
    setOnline(false);
    await waitFor(() => {
      expect(screen.getByLabelText(st("fields.diagnose_limit"))).toBeDisabled();
    });
    expect(screen.getByLabelText(st("fields.diagnose_limit"))).toHaveValue("12");
    expect(screen.getByLabelText(st("fields.shortcuts"))).toBeDisabled();
    expect(screen.getAllByText(st("offline")).length).toBeGreaterThan(0);
  });

  test("f10_r08_minutes_and_days_are_saved_to_the_profile_keeping_other_defaults", async () => {
    const user = userEvent.setup();
    const gateway = served();
    renderApp({ path: "/settings", gateway });
    await user.selectOptions(await screen.findByLabelText(st("fields.days_per_week")), "3");
    await screen.findByText(st("saved"));
    expect(gateway.identity.profileWrites.at(-1)?.body).toEqual({
      days_per_week: 3,
      onboarding_done: true,
    });
    expect(gateway.identity.profile.defaults_used).toEqual(["minutes_per_day"]);
  });

  test("f10_r08_a_settings_load_failure_shows_a_retry", async () => {
    const gateway = served();
    gateway.script("GET /api/v1/me/settings", { status: 500, code: "INTERNAL" });
    renderApp({ path: "/settings", gateway });
    expect(await screen.findByRole("alert")).toHaveAttribute("data-state", "error-system");
  });

  test("f10_r08_the_header_theme_and_the_account_shortcuts_save_one_field", async () => {
    const user = userEvent.setup();
    const gateway = served();
    renderApp({ path: "/account", gateway });
    await user.click(await screen.findByRole("radio", { name: "Dark" }));
    await waitFor(() => {
      expect(gateway.identity.settingsWrites).toEqual([{ theme: "dark" }]);
    });
    await user.click(screen.getByRole("checkbox"));
    await waitFor(() => {
      expect(gateway.identity.settingsWrites.at(-1)).toEqual({ shortcuts: false });
    });
  });

  test("f10_r08_a_failed_header_save_keeps_the_local_value_and_tells_so", async () => {
    const user = userEvent.setup();
    const gateway = served();
    renderApp({ path: "/account", gateway });
    await screen.findByRole("radio", { name: "Dark" });
    gateway.identity.settingsWriteStatus = 500;
    await user.click(screen.getByRole("radio", { name: "Dark" }));
    expect(await screen.findByText(/Could not save/)).toBeVisible();
    expect(html().dataset["theme"]).toBe("dark");
  });

  test("f10_r08_the_device_only_never_is_explained_and_can_be_dropped", async () => {
    const user = userEvent.setup();
    localStorage.setItem(
      "learn-ielts:diagnosis-prefs:v1",
      JSON.stringify({ transcriptAfter: "never" }),
    );
    const gateway = served();
    renderApp({ path: "/settings", gateway });
    expect(await screen.findByText(st("transcriptNever"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: st("useAccountValue") }));
    expect(screen.queryByText(st("transcriptNever"))).not.toBeInTheDocument();
    expect(JSON.parse(localStorage.getItem("learn-ielts:diagnosis-prefs:v1") ?? "{}")).toEqual({
      transcriptAfter: 2,
    });
  });

  test("f10_r11_explain_language_follows_the_setting", async () => {
    const lesson = (gateway: FakeGateway) => {
      gateway.grammar.lessons.set("GR-2-04", makeLesson("GR-2-04"));
      gateway.grammar.startStep = "rule";
    };
    const only = served();
    lesson(only);
    only.identity.settings = { ...only.identity.settings, explain_lang: "vi" };
    const one = renderApp({ path: "/grammar/lesson/GR-2-04", gateway: only, language: "en" });
    await screen.findByText("The rule text. (vi)");
    expect(screen.queryByText("The rule text.")).not.toBeInTheDocument();
    one.unmount();

    const both = served();
    lesson(both);
    both.identity.settings = { ...both.identity.settings, explain_lang: "both" };
    const two = renderApp({ path: "/grammar/lesson/GR-2-04", gateway: both, language: "en" });
    await screen.findByText("The rule text. (vi)");
    expect(screen.getByText("The rule text.")).toBeVisible();
    two.unmount();

    const failing = served();
    lesson(failing);
    failing.script("GET /api/v1/me/settings", { status: 500, code: "INTERNAL" });
    renderApp({ path: "/grammar/lesson/GR-2-04", gateway: failing, language: "en" });
    await screen.findByText("The rule text.");
    expect(screen.queryByText("The rule text. (vi)")).not.toBeInTheDocument();
  });

  test("f10_r08_privacy_page_names_no_provider_and_no_retention_period", async () => {
    const view = renderApp({ path: "/settings/privacy", gateway: served() });
    await screen.findByRole("heading", { level: 1, name: st("privacy.title") });
    for (const heading of ["privateTitle", "adminTitle", "aiTitle", "deleteTitle"]) {
      expect(
        screen.getByRole("heading", { level: 2, name: st(`privacy.${heading}`) }),
      ).toBeVisible();
    }
    for (const feature of ["grammarCheck", "wordFill", "transcriptTranslation", "lessonWriting"]) {
      expect(screen.getByText(st(`privacy.aiFeature.${feature}`))).toBeVisible();
    }
    const text = view.container.textContent;
    expect(text).not.toMatch(/openai|anthropic|google|gemini|claude|gpt|azure|mistral|deepseek/i);
    const days = Array.from(text.matchAll(/(\d+)\s*(days?|months?|years?)/gi)).map((m) => m[0]);
    expect(days).toEqual(["7 days"]);
  });

  test("f10_r13_the_settings_page_shows_the_zone_and_never_changes_it_alone", async () => {
    const gateway = served();
    const device = Intl.DateTimeFormat().resolvedOptions().timeZone;
    gateway.me = { ...gateway.me, tz: device === "Asia/Tokyo" ? "Europe/Paris" : "Asia/Tokyo" };
    renderApp({ path: "/settings", gateway });
    await screen.findByText(st("timeZone.current", { zone: gateway.me.tz }));
    expect(
      screen.getByRole("button", { name: st("timeZone.useDevice", { zone: device }) }),
    ).toBeVisible();
    expect(gateway.count("PATCH /api/v1/me")).toBe(0);
  });

  test("f10_r08_settings_and_privacy_are_accessible_on_a_phone_in_both_languages", async () => {
    setViewport(360);
    for (const language of ["en", "vi"] as const) {
      for (const path of ["/settings", "/settings/privacy"]) {
        const view = renderApp({ path, gateway: served(), language });
        await screen.findByRole("heading", { level: 1 });
        await waitFor(() => {
          expect(view.container.querySelectorAll("section").length).toBeGreaterThan(0);
        });
        expect(await violationsIn(view.container)).toEqual([]);
        const main = document.querySelector("main") as HTMLElement;
        expect(main.scrollWidth).toBeLessThanOrEqual(main.clientWidth);
        view.unmount();
      }
    }
  });

  test("f10_r08_the_account_menu_and_more_page_link_to_settings", async () => {
    const gateway = served();
    renderApp({ path: "/more", gateway });
    expect(await screen.findByRole("link", { name: "Settings" })).toHaveAttribute(
      "href",
      "/settings",
    );
  });
});
