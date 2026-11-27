import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import "../../test/idb";
import { FakeGateway } from "../../test/fake-gateway";
import { ATTEMPT_ID } from "../../test/fake-practice";
import { renderApp } from "../../test/render-app";

const SECTION = "0192f2a0-0000-7000-8000-0000000000b1";
const CREATE = "POST /api/v1/attempts";

function setup(section: { skill?: string; exam_allowed?: boolean; reasons?: string[] } = {}) {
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
  const view = renderApp({
    path: `/library/tests/${record.summary.id}`,
    gateway,
    language: "en",
  });
  return { ...view, gateway };
}

async function start(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("button", { name: "Take as an exam" }));
  return screen.findByRole("dialog");
}

describe("starting an exam from the library", () => {
  test("f02_r03_start_exam_from_the_library", async () => {
    const user = userEvent.setup();
    const rig = setup();
    const dialog = await start(user);
    expect(within(dialog).getByText("Start the exam?")).toBeInTheDocument();
    expect(
      within(dialog).getByText("The audio plays once and the clock cannot be paused."),
    ).toBeInTheDocument();
    const confirm = within(dialog).getByRole("button", { name: "Start the exam" });
    fireEvent.click(confirm);
    fireEvent.click(confirm);
    await screen.findByRole("heading", { name: /Sound check/ });
    const calls = rig.gateway.calls.filter((c) => `${c.method} ${c.path}` === CREATE);
    expect(calls).toHaveLength(1);
    expect(calls[0]?.body).toMatchObject({
      mode: "exam",
      target: { type: "section", id: SECTION },
      options: { device_name: expect.any(String) as unknown },
    });
    const id = rig.router.state.location.pathname.replace("/exam/", "");
    expect(rig.router.state.location.pathname).toMatch(/^\/exam\//);
    expect(sessionStorage.getItem(`learn-ielts:lease:${rig.gateway.me.id}:${id}`)).toBe(
      rig.gateway.practice.attempt(id).token,
    );
  });

  test("f02_r03_cancelling_the_dialog_starts_nothing", async () => {
    const user = userEvent.setup();
    const rig = setup();
    const dialog = await start(user);
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(rig.gateway.count(CREATE)).toBe(0);
    expect(rig.router.state.location.pathname).toMatch(/^\/library\/tests\//);
  });

  test("f02_r03_start_exam_errors", async () => {
    const user = userEvent.setup();

    // An exam is already open: go to it.
    const open = setup();
    open.gateway.practice.seed({ id: ATTEMPT_ID, owner: open.gateway.me.id, state: "sound_check" });
    let dialog = await start(user);
    await user.click(within(dialog).getByRole("button", { name: "Start the exam" }));
    await screen.findByRole("button", { name: "Continue here" });
    expect(open.router.state.location.pathname).toBe(`/exam/${ATTEMPT_ID}`);
    open.unmount();

    // The server lists why the exam cannot start.
    const refused = setup();
    refused.gateway.practice.refused.set(SECTION, ["MISSING_AUDIO"]);
    dialog = await start(user);
    await user.click(within(dialog).getByRole("button", { name: "Start the exam" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The audio is missing.");
    refused.unmount();

    // A server that cannot answer: a retry line, then the same press works.
    const down = setup();
    down.gateway.script(CREATE, { status: 503, code: "UNAVAILABLE" });
    dialog = await start(user);
    await user.click(within(dialog).getByRole("button", { name: "Start the exam" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not start the exam");
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await screen.findByRole("heading", { name: /Sound check/ });
    const keys = down.gateway.calls
      .filter((c) => `${c.method} ${c.path}` === CREATE)
      .map((c) => c.key);
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBe(keys[1]);
  });

  test("f02_r03_a_section_of_another_skill_stays_locked_with_its_reason", async () => {
    const user = userEvent.setup();
    const rig = setup({ skill: "reading", exam_allowed: false, reasons: ["SKILL_NOT_AVAILABLE"] });
    const button = await screen.findByRole("button", { name: "Take as an exam" });
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(screen.getByText("This kind of exam is not available yet.")).toBeInTheDocument();
    await user.click(button);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(rig.gateway.count(CREATE)).toBe(0);
  });
});
