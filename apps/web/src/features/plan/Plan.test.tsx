import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, test } from "vitest";

import { i18n } from "../../i18n/setup";
import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";

const pt = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "plan")(key, values);
const on = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "onboarding")(key, values);
const st = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "settings")(key, values);

function learner(): FakeGateway {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.identity.served = true;
  gateway.identity.profile = {
    ...gateway.identity.profile,
    onboarding_done: true,
    exam_date: "2099-03-01",
    defaults_used: ["minutes_per_day", "days_per_week"],
  };
  gateway.daily.plan = {
    sessions_per_week: 4,
    minutes: 30,
    target_date: "2099-03-01",
    source: "suggested",
    reasons: [{ code: "GAP_TO_TARGET", params: { skill: "listening" } }],
    warnings: [{ code: "TARGET_FAR", params: {} }],
  };
  return gateway;
}

const PUT = "PUT /api/v1/study-plan";
const IN_PAST = {
  status: 422,
  code: "VALIDATION_FAILED",
  errors: [{ field: "target_date", code: "IN_PAST" }],
};
const planBodies = (gateway: FakeGateway) =>
  gateway.calls
    .filter((call) => call.method === "PUT" && call.path === "/api/v1/study-plan")
    .map((call) => call.body);

/** A plan the learner saved earlier, whose target date has since passed. */
function passedPlan(): FakeGateway {
  const gateway = learner();
  gateway.daily.plan = { ...gateway.daily.plan, source: "user", target_date: "2020-01-05" };
  return gateway;
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});

describe("study plan", () => {
  test("f10_r12_plan_shows_reasons_and_saves", async () => {
    const user = userEvent.setup();
    const gateway = learner();
    const view = renderApp({ path: "/welcome?step=done", gateway });
    const sessions = await screen.findByLabelText(pt("sessions"));
    expect(sessions).toHaveValue(4);
    expect(screen.getByLabelText(pt("minutes"))).toHaveValue(30);
    expect(
      screen.getByText(pt("reason.GAP_TO_TARGET_SKILL", { skill: pt("skill.listening") })),
    ).toBeVisible();
    expect(screen.getByText(pt("reason.TARGET_FAR"))).toBeVisible();
    expect(screen.getByRole("heading", { name: /30 minutes/ })).toBeVisible();
    expect(screen.getByRole("link", { name: on("final.start") })).toHaveAttribute("href", "/");
    expect(document.body.textContent).not.toMatch(/you will (get|reach)/i);
    expect(await violationsIn(view.container)).toEqual([]);

    await user.clear(screen.getByLabelText(pt("minutes")));
    await user.type(screen.getByLabelText(pt("minutes")), "45");
    await user.click(screen.getByRole("button", { name: pt("save") }));
    await screen.findByText(pt("saved"));
    expect(gateway.daily.planWrites).toEqual([
      { sessions_per_week: 4, minutes: 45, target_date: null },
    ]);

    gateway.script("PUT /api/v1/study-plan", {
      status: 422,
      code: "VALIDATION_FAILED",
      errors: [{ field: "target_date", code: "IN_PAST" }],
    });
    const date = screen.getByLabelText(pt("date"));
    await user.clear(date);
    await user.type(date, "2020-01-05");
    await user.click(screen.getByRole("button", { name: pt("save") }));
    await waitFor(() => {
      expect(date).toHaveAccessibleDescription(pt("pastDate"));
    });
    expect(date).toHaveValue("2020-01-05");
  });

  test("f10_r12_a_failing_plan_does_not_block_leaving", async () => {
    const gateway = learner();
    gateway.script("GET /api/v1/study-plan", { status: 500, code: "INTERNAL" });
    renderApp({ path: "/welcome?step=done", gateway });
    expect(await screen.findByRole("link", { name: on("final.start") })).toBeVisible();
    expect(await screen.findByRole("button", { name: pt("retry") })).toBeVisible();
    expect(screen.getByRole("link", { name: on("final.home") })).toBeVisible();
  });

  test("f10_r12_step_three_keeps_a_saved_plan_in_step", async () => {
    const user = userEvent.setup();
    const gateway = learner();
    gateway.daily.plan = { ...gateway.daily.plan, source: "user", target_date: "2099-09-09" };
    renderApp({ path: "/welcome?step=3", gateway });
    const minutes = await screen.findByLabelText(on("steps.3.minutes"));
    await user.clear(minutes);
    await user.type(minutes, "60");
    await user.click(screen.getByRole("button", { name: on("next") }));
    await screen.findByRole("heading", { name: on("steps.4.title") });
    expect(gateway.daily.planWrites).toEqual([
      { sessions_per_week: 4, minutes: 60, target_date: "2099-09-09" },
    ]);
  });

  test("f10_r12_settings_saves_plan_and_profile", async () => {
    const user = userEvent.setup();
    const gateway = learner();
    renderApp({ path: "/settings", gateway });
    const minutes = await screen.findByLabelText(st("fields.minutes_per_day"));
    await waitFor(() => {
      expect(minutes).toHaveValue("30");
    });
    expect(screen.getByLabelText(st("fields.days_per_week"))).toHaveValue("4");
    await user.selectOptions(minutes, "45");
    await waitFor(() => {
      expect(gateway.identity.profileWrites).toHaveLength(1);
    });
    expect(gateway.daily.planWrites[0]).toEqual({
      sessions_per_week: 4,
      minutes: 45,
      target_date: null,
    });
    expect(gateway.identity.profileWrites[0]?.body).toMatchObject({ minutes_per_day: 45 });
    expect(gateway.identity.profileWrites[0]?.body).not.toHaveProperty("days_per_week");

    await screen.findByText(st("saved"));
    await user.selectOptions(screen.getByLabelText(st("fields.days_per_week")), "10");
    await waitFor(() => {
      expect(gateway.daily.planWrites).toHaveLength(2);
    });
    expect(gateway.daily.planWrites[1]).toMatchObject({ sessions_per_week: 10, minutes: 45 });
    await screen.findByText(st("saved"));
    expect(gateway.identity.profileWrites).toHaveLength(1);
  });

  test("f10_r12_settings_two_quick_changes_both_reach_the_plan", async () => {
    const user = userEvent.setup();
    const gateway = learner();
    gateway.delayNext(PUT, 80);
    renderApp({ path: "/settings", gateway });
    const minutes = await screen.findByLabelText(st("fields.minutes_per_day"));
    const days = screen.getByLabelText(st("fields.days_per_week"));
    await waitFor(() => {
      expect(minutes).toHaveValue("30");
    });
    await user.selectOptions(minutes, "45");
    await user.selectOptions(days, "7");
    expect(minutes).toHaveValue("45");
    expect(days).toHaveValue("7");
    expect(minutes).toBeEnabled();
    expect(days).toBeEnabled();
    expect(gateway.daily.planWrites).toHaveLength(0);
    await waitFor(() => {
      expect(gateway.identity.profileWrites).toHaveLength(2);
    });
    expect(gateway.daily.planWrites).toEqual([
      { sessions_per_week: 4, minutes: 45, target_date: null },
      { sessions_per_week: 7, minutes: 45, target_date: null },
    ]);
    expect(gateway.identity.profile).toMatchObject({ minutes_per_day: 45, days_per_week: 7 });
    expect(await screen.findByText(st("saved"))).toBeVisible();
    expect(minutes).toHaveValue("45");
    expect(days).toHaveValue("7");
  });

  test("f10_r12_settings_the_last_choice_of_one_field_wins", async () => {
    const user = userEvent.setup();
    const gateway = learner();
    gateway.delayNext(PUT, 80);
    renderApp({ path: "/settings", gateway });
    const minutes = await screen.findByLabelText(st("fields.minutes_per_day"));
    await waitFor(() => {
      expect(minutes).toHaveValue("30");
    });
    await user.selectOptions(minutes, "45");
    await user.selectOptions(minutes, "60");
    await user.selectOptions(minutes, "90");
    expect(await screen.findByText(st("saved"))).toBeVisible();
    expect(gateway.daily.planWrites.map((body) => body["minutes"])).toEqual([45, 90]);
    expect(gateway.identity.profile.minutes_per_day).toBe(90);
    expect(minutes).toHaveValue("90");
  });

  test("f10_r12_settings_a_failed_change_is_told_and_not_sent_with_the_next", async () => {
    const user = userEvent.setup();
    const gateway = learner();
    gateway.delayNext(PUT, 80);
    gateway.script(PUT, { status: 500, code: "INTERNAL" });
    renderApp({ path: "/settings", gateway });
    const minutes = await screen.findByLabelText(st("fields.minutes_per_day"));
    await waitFor(() => {
      expect(minutes).toHaveValue("30");
    });
    await user.selectOptions(minutes, "45");
    await user.selectOptions(screen.getByLabelText(st("fields.days_per_week")), "7");
    await waitFor(() => {
      expect(gateway.identity.profile.days_per_week).toBe(7);
    });
    expect(gateway.daily.planWrites).toEqual([
      { sessions_per_week: 7, minutes: 30, target_date: null },
    ]);
    expect(
      await screen.findByText(st("failed", { setting: st("fields.minutes_per_day") })),
    ).toBeVisible();
    await waitFor(() => {
      expect(screen.getByLabelText(st("fields.days_per_week"))).toHaveValue("7");
    });
    expect(minutes).toHaveValue("30");
  });

  test("f10_r12_a_passed_target_date_does_not_block_settings", async () => {
    const user = userEvent.setup();
    const gateway = passedPlan();
    gateway.script(PUT, IN_PAST);
    renderApp({ path: "/settings", gateway });
    const minutes = await screen.findByLabelText(st("fields.minutes_per_day"));
    await waitFor(() => {
      expect(minutes).toHaveValue("30");
    });
    await user.selectOptions(minutes, "45");
    expect(await screen.findByText(st("saved"))).toBeVisible();
    expect(planBodies(gateway)).toEqual([
      { sessions_per_week: 4, minutes: 45, target_date: "2020-01-05" },
      { sessions_per_week: 4, minutes: 45, target_date: null },
    ]);
    expect(gateway.identity.profileWrites).toHaveLength(1);
  });

  test("f10_r12_a_passed_target_date_does_not_block_step_three", async () => {
    const user = userEvent.setup();
    const gateway = passedPlan();
    gateway.script(PUT, IN_PAST);
    renderApp({ path: "/welcome?step=3", gateway });
    const minutes = await screen.findByLabelText(on("steps.3.minutes"));
    await user.clear(minutes);
    await user.type(minutes, "60");
    await user.click(screen.getByRole("button", { name: on("next") }));
    await screen.findByRole("heading", { name: on("steps.4.title") });
    expect(planBodies(gateway).at(-1)).toEqual({
      sessions_per_week: 4,
      minutes: 60,
      target_date: null,
    });
    expect(gateway.daily.plan.minutes).toBe(60);
  });

  test("f10_r12_a_failing_plan_save_does_not_block_step_three", async () => {
    const user = userEvent.setup();
    const gateway = passedPlan();
    gateway.script(PUT, { status: 500, code: "INTERNAL" });
    renderApp({ path: "/welcome?step=3", gateway });
    const minutes = await screen.findByLabelText(on("steps.3.minutes"));
    await user.clear(minutes);
    await user.type(minutes, "60");
    await user.click(screen.getByRole("button", { name: on("next") }));
    expect(await screen.findByRole("heading", { name: on("steps.4.title") })).toBeVisible();
  });

  test("f10_r12_the_form_starts_from_the_fetched_plan", async () => {
    const gateway = learner();
    const view = renderApp({ path: "/welcome?step=done", gateway });
    expect(await screen.findByLabelText(pt("minutes"))).toHaveValue(30);
    await act(() => view.router.navigate("/welcome?step=3"));
    await screen.findByLabelText(on("steps.3.minutes"));
    gateway.daily.plan = { ...gateway.daily.plan, minutes: 60 };
    gateway.delayNext("GET /api/v1/study-plan", 30);
    await act(() => view.router.navigate("/welcome?step=done"));
    await screen.findByRole("heading", { name: /60 minutes/ });
    expect(screen.getByLabelText(pt("minutes"))).toHaveValue(60);
  });
});
