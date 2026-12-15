import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import "../../test/idb";
import { FakeGateway } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";

const SECTION = "0192f2a0-0000-7000-8000-0000000000b1";
const CREATE = "POST /api/v1/attempts";

function setup(section: { exam_allowed?: boolean; reasons?: string[] } = {}) {
  const gateway = new FakeGateway({ signedIn: true });
  const record = gateway.content.addTest(
    gateway.me.id,
    {},
    {
      sections: [
        {
          id: SECTION,
          skill: "listening",
          complete: true,
          exam_allowed: true,
          reasons: [],
          ...section,
        } as never,
      ],
    },
  );
  const view = renderApp({ path: `/library/tests/${record.summary.id}`, gateway, language: "en" });
  return { ...view, gateway };
}

describe("starting practice from the library", () => {
  test("f02_r02_start_practice_dialog", async () => {
    const user = userEvent.setup();
    const rig = setup();
    await user.click(await screen.findByRole("button", { name: "Practice" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("radio", { name: "None" })).toBeChecked();
    expect(within(dialog).getByRole("radio", { name: "After each group" })).toBeChecked();
    await user.click(within(dialog).getByRole("radio", { name: "20 minutes" }));
    await user.click(within(dialog).getByRole("radio", { name: "After each question" }));
    await user.click(within(dialog).getByRole("button", { name: "Start practice" }));
    await waitFor(() => {
      expect(rig.router.state.location.pathname).toMatch(/^\/practice\//);
    });
    const calls = rig.gateway.calls.filter((c) => `${c.method} ${c.path}` === CREATE);
    expect(calls).toHaveLength(1);
    expect(calls[0]?.body).toMatchObject({
      mode: "practice",
      target: { type: "section", id: SECTION },
      options: { timer_ms: 1_200_000, reveal: "after_question" },
    });
    expect(calls[0]?.key).not.toBeNull();
    expect(rig.router.state.location.pathname).toMatch(/^\/practice\//);
    const id = rig.router.state.location.pathname.replace("/practice/", "");
    expect(sessionStorage.getItem(`learn-ielts:lease:${rig.gateway.me.id}:${id}`)).toBe(
      rig.gateway.practice.attempt(id).token,
    );
  });

  test("f02_r02_practice_is_locked_like_the_exam", async () => {
    const user = userEvent.setup();
    const rig = setup({ exam_allowed: false, reasons: ["MISSING_AUDIO"] });
    await user.click(await screen.findByRole("button", { name: "Practice" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(rig.gateway.count(CREATE)).toBe(0);
  });

  test("f02_r02_practice_refusal_reasons_are_shown", async () => {
    const user = userEvent.setup();
    const rig = setup();
    rig.gateway.practice.refused.set(SECTION, ["MISSING_AUDIO"]);
    await user.click(await screen.findByRole("button", { name: "Practice" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Start practice" }));
    expect(await screen.findByText("The audio is missing.")).toBeInTheDocument();
  });
});
