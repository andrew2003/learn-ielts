import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, test } from "vitest";

import { i18n } from "../../i18n/setup";
import { violationsIn } from "../../test/a11y";
import { DEFAULT_ME, FakeGateway } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";
import { setViewport } from "../../test/viewport";

const on = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "onboarding")(key, values);

function newLearner(): FakeGateway {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.identity.served = true;
  return gateway;
}

const button = (name: string) => screen.getByRole("button", { name });

beforeEach(() => {
  sessionStorage.clear();
  localStorage.clear();
});

describe("first run", () => {
  test("f10_r01_a_new_learner_is_sent_to_welcome_once", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    const view = renderApp({ path: "/", gateway });
    await screen.findByRole("heading", { name: on("steps.1.title") });
    for (let step = 1; step <= 5; step += 1) {
      await screen.findByRole("heading", { name: on(`steps.${String(step)}.title`) });
      await user.click(button(on("skip")));
    }
    await screen.findByText(/Your first session/);
    expect(gateway.identity.profileWrites).toHaveLength(1);
    expect(gateway.identity.profileWrites[0]?.body).toEqual({ onboarding_done: true });
    await user.click(screen.getByRole("link", { name: on("final.home") }));
    await screen.findByRole("heading", { name: "Home" });
    view.unmount();

    sessionStorage.clear();
    renderApp({ path: "/", gateway });
    await screen.findByRole("heading", { name: "Home" });
    expect(screen.queryByRole("heading", { name: on("steps.1.title") })).not.toBeInTheDocument();
  });

  test("f10_r01_a_visit_that_left_the_flow_is_not_sent_back", async () => {
    sessionStorage.setItem(`learn-ielts.welcome-shown.${DEFAULT_ME.id}`, "1");
    renderApp({ path: "/", gateway: newLearner() });
    await screen.findByRole("heading", { name: "Home" });
  });

  test("f10_r01_the_welcome_flag_belongs_to_one_account", async () => {
    sessionStorage.setItem("learn-ielts.welcome-shown.0192f3c0-0000-7000-8000-0000000000aa", "1");
    renderApp({ path: "/", gateway: newLearner() });
    await screen.findByRole("heading", { name: on("steps.1.title") });
  });

  test("f10_r01_getprofile_failing_does_not_block_home", async () => {
    const gateway = newLearner();
    gateway.identity.profileStatus = 500;
    renderApp({ path: "/", gateway });
    await screen.findByRole("heading", { name: "Home" });
    await waitFor(() => {
      expect(gateway.count("GET /api/v1/me/profile")).toBeGreaterThan(0);
    });
    expect(screen.queryByRole("heading", { name: on("steps.1.title") })).not.toBeInTheDocument();
  });

  test("f10_r01_next_and_skip_have_the_same_size_on_every_step", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    gateway.identity.profile = {
      ...gateway.identity.profile,
      exam_date: "2099-01-01",
      defaults_used: [],
    };
    renderApp({ path: "/welcome?step=1", gateway });
    for (let step = 1; step <= 5; step += 1) {
      await screen.findByRole("heading", { name: on(`steps.${String(step)}.title`) });
      const next = button(on(step === 5 ? "finish" : "next"));
      const skip = button(on("skip"));
      for (const control of [next, skip]) {
        const sizeClasses = Array.from(control.classList).filter(
          (name) => name.startsWith("ui-button") && !name.startsWith("ui-button--"),
        );
        expect(sizeClasses).toEqual(["ui-button"]);
      }
      skip.focus();
      expect(skip).toHaveFocus();
      next.focus();
      expect(next).toHaveFocus();
      if (step < 5) {
        await user.click(skip);
      }
    }
    expect(gateway.identity.profile.exam_date).toBe("2099-01-01");
    expect(gateway.identity.profileWrites).toHaveLength(0);
  });

  test("f10_r01_only_chosen_fields_are_saved", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    renderApp({ path: "/welcome?step=2", gateway });
    await user.selectOptions(await screen.findByLabelText(on("steps.2.target")), "6.5");
    await user.type(screen.getByLabelText(on("steps.2.exam")), "2099-05-01");
    await user.click(button(on("next")));
    await screen.findByRole("heading", { name: on("steps.3.title") });
    expect(gateway.identity.profileWrites).toHaveLength(1);
    expect(gateway.identity.profileWrites[0]?.body).toEqual({
      target_band: { overall: 6.5 },
      exam_date: "2099-05-01",
    });
    expect(screen.getAllByText(on("default"))).toHaveLength(2);

    await user.clear(screen.getByLabelText(on("steps.3.minutes")));
    await user.type(screen.getByLabelText(on("steps.3.minutes")), "30");
    await user.click(button(on("next")));
    await screen.findByRole("heading", { name: on("steps.4.title") });
    const second = gateway.identity.profileWrites[1]?.body;
    expect(second).toEqual({
      target_band: { overall: 6.5 },
      exam_date: "2099-05-01",
      minutes_per_day: 30,
    });
    expect(second).not.toHaveProperty("days_per_week");
  });

  test("f10_r01_a_412_is_retried_once_with_fresh_data", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    renderApp({ path: "/welcome?step=2", gateway });
    gateway.identity.conflicts = 1;
    await user.selectOptions(await screen.findByLabelText(on("steps.2.target")), "7");
    await user.click(button(on("next")));
    await screen.findByRole("heading", { name: on("steps.3.title") });
    expect(gateway.identity.profileWrites).toHaveLength(2);
    expect(gateway.identity.profileWrites[1]?.body).toEqual({ target_band: { overall: 7 } });
    expect(gateway.count("GET /api/v1/me/profile")).toBe(2);

    gateway.identity.conflicts = 2;
    await user.click(button(on("back")));
    await user.selectOptions(await screen.findByLabelText(on("steps.2.target")), "7.5");
    await user.click(button(on("next")));
    expect(await screen.findByText(on("conflict"))).toBeVisible();
    gateway.identity.conflicts = 0;
    await user.click(button(on("tryAgain")));
    await screen.findByRole("heading", { name: on("steps.3.title") });
    expect(gateway.identity.profile.target_band.overall).toBe(7.5);
  });

  test("f10_r01_far_target_warns_but_never_blocks", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    renderApp({ path: "/welcome?step=2", gateway });
    await user.selectOptions(await screen.findByLabelText(on("steps.2.current")), "4");
    await user.selectOptions(screen.getByLabelText(on("steps.2.target")), "7");
    expect(screen.getByText(on("steps.2.far"))).toBeVisible();
    await user.click(button(on("next")));
    await screen.findByRole("heading", { name: on("steps.3.title") });
    expect(gateway.identity.profile.target_band.overall).toBe(7);
    expect(document.body.textContent).not.toMatch(/you will (get|reach)/i);
  });

  test("f10_r01_past_exam_date_is_a_field_error", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    renderApp({ path: "/welcome?step=2", gateway });
    await user.type(await screen.findByLabelText(on("steps.2.exam")), "2020-02-01");
    await user.click(button(on("next")));
    const field = screen.getByLabelText(on("steps.2.exam"));
    expect(field).toHaveAccessibleDescription(on("steps.2.pastDate"));
    expect(gateway.identity.profileWrites).toHaveLength(0);
    expect(screen.getByRole("heading", { name: on("steps.2.title") })).toBeVisible();
  });

  test("f10_r01_step_four_writes_settings_not_the_profile", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    renderApp({ path: "/welcome?step=4", gateway });
    await user.click(await screen.findByRole("radio", { name: on("explain.both") }));
    await user.click(button(on("next")));
    await screen.findByRole("heading", { name: on("steps.5.title") });
    expect(gateway.identity.settingsWrites).toEqual([{ explain_lang: "both" }]);
    expect(gateway.identity.profileWrites).toHaveLength(0);
  });

  test("f10_r01_the_last_screen_names_minutes_and_listening_level", async () => {
    const gateway = newLearner();
    gateway.identity.profile = {
      ...gateway.identity.profile,
      minutes_per_day: 30,
      defaults_used: ["days_per_week"],
      onboarding_done: true,
    };
    // The server answers the learner's own minutes as their plan.
    gateway.daily.plan = { ...gateway.daily.plan, minutes: 30, source: "user", reasons: [] };
    gateway.learning.level = { level: 2, open_part: 1, reason: "PLACED", placed_at: null };
    const view = renderApp({ path: "/welcome?step=done", gateway });
    await screen.findByText(on("final.session", { minutes: 30, level: 2 }));
    expect(screen.getByRole("link", { name: on("final.start") })).toHaveAttribute("href", "/");
    expect(view.container.textContent).not.toMatch(/band/i);
    view.unmount();

    const failing = newLearner();
    failing.learning.fail("getListeningLevel", { status: 500, code: "INTERNAL" });
    renderApp({ path: "/welcome?step=done", gateway: failing });
    await screen.findByText(on("final.session", { minutes: 20, level: 1 }));
  });

  test("f10_r01_leaving_in_the_middle_comes_back_to_step_one_with_saved_values", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    const first = renderApp({ path: "/welcome?step=2", gateway });
    await user.selectOptions(await screen.findByLabelText(on("steps.2.target")), "6");
    await user.click(button(on("next")));
    await screen.findByRole("heading", { name: on("steps.3.title") });
    first.unmount();

    sessionStorage.clear();
    renderApp({ path: "/", gateway });
    await screen.findByRole("heading", { name: on("steps.1.title") });
    await userEvent.setup().click(button(on("next")));
    const target = await screen.findByLabelText(on("steps.2.target"));
    expect(target).toHaveValue("6");
  });

  test("f10_r13_time_zone_is_never_changed_silently", async () => {
    const user = userEvent.setup();
    const gateway = newLearner();
    const device = Intl.DateTimeFormat().resolvedOptions().timeZone;
    gateway.me = { ...gateway.me, tz: device === "Asia/Tokyo" ? "Europe/Paris" : "Asia/Tokyo" };
    const view = renderApp({ path: "/welcome?step=1", gateway });
    const use = await screen.findByRole("button", { name: new RegExp(device.replace("/", "\\/")) });
    expect(gateway.count("PATCH /api/v1/me")).toBe(0);
    await user.click(use);
    await waitFor(() => {
      expect(gateway.me.tz).toBe(device);
    });
    expect(
      gateway.calls.filter((call) => call.method === "PATCH" && call.path === "/api/v1/me"),
    ).toHaveLength(1);
    view.unmount();

    const same = newLearner();
    same.me = { ...same.me, tz: device };
    renderApp({ path: "/welcome?step=1", gateway: same });
    await screen.findByRole("heading", { name: on("steps.1.title") });
    expect(screen.queryByRole("button", { name: /time zone \(/i })).not.toBeInTheDocument();
  });

  test("f10_r01_every_step_is_accessible_on_a_phone_in_both_languages", async () => {
    setViewport(360);
    for (const language of ["en", "vi"] as const) {
      for (const step of [1, 2, 3, 4, 5, "done"]) {
        const gateway = newLearner();
        const view = renderApp({ path: `/welcome?step=${String(step)}`, gateway, language });
        await screen.findByRole("heading", { level: 1 });
        await new Promise((resolve) => setTimeout(resolve, 20));
        expect(await violationsIn(view.container)).toEqual([]);
        const main = document.querySelector("main") as HTMLElement;
        expect(main.scrollWidth).toBeLessThanOrEqual(main.clientWidth);
        view.unmount();
      }
    }
    expect(within(document.body).queryByText(/Missing/)).toBeNull();
  });
});
