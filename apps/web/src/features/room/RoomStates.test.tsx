import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import "../../test/idb";
import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { ATTEMPT_ID } from "../../test/fake-practice";
import { renderApp } from "../../test/render-app";
import { openRoom } from "../../test/room-harness";
import { setViewport } from "../../test/viewport";
import { viText } from "../../test/vi";

beforeEach(() => {
  setViewport(360);
});
afterEach(() => {
  vi.restoreAllMocks();
  window.dispatchEvent(new Event("online"));
});

describe("room states", () => {
  test("f13_r08_room_five_states_keyboard_360", async () => {
    const user = userEvent.setup();

    // loading
    const slow = new FakeGateway({ signedIn: true });
    slow.delayNext(`GET /api/v1/attempts/${ATTEMPT_ID}`, 400);
    const loading = openRoom({ gateway: slow, state: "listening", remainingMs: 600_000 });
    expect(await screen.findByText("Loading")).toBeInTheDocument();
    expect(await violationsIn(document.body)).toEqual([]);
    await screen.findByRole("heading", { name: "Part 1" });
    loading.unmount();

    // a 404 from the server
    const missing = new FakeGateway({ signedIn: true });
    const lost = renderApp({
      gateway: missing,
      path: "/exam/0192f9a0-7c3e-7b52-9a10-3d5e8f1a9999",
    });
    await screen.findByRole("button", { name: "Back to Home" });
    expect(await violationsIn(document.body)).toEqual([]);
    expect(screen.queryAllByRole("textbox")).toHaveLength(0);
    lost.unmount();

    // a system error
    const broken = new FakeGateway({ signedIn: true });
    broken.script(`GET /api/v1/attempts/${ATTEMPT_ID}`, { status: 500, code: "INTERNAL" });
    const failed = openRoom({ gateway: broken, state: "listening", remainingMs: 600_000 });
    await screen.findByText("Sorry, something went wrong on our side.");
    expect(await violationsIn(document.body)).toEqual([]);
    failed.unmount();

    // empty
    const empty = openRoom({ state: "listening", remainingMs: 600_000, questions: [] });
    await screen.findByText("This exam has no questions.");
    expect(await violationsIn(document.body)).toEqual([]);
    empty.unmount();

    // offline, with the room open
    const online = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    act(() => {
      window.dispatchEvent(new Event("offline"));
    });
    await screen.findByText("Offline. Your answers are saved on this device.");
    expect(await violationsIn(document.body)).toEqual([]);

    // keyboard: the first Tab reaches the Exit button, then the Display button and the tools, then the first input
    await user.tab();
    expect(screen.getByRole("button", { name: "Exit" })).toHaveFocus();
    for (let i = 0; i < 10 && document.activeElement?.tagName !== "INPUT"; i += 1) {
      await user.tab();
    }
    expect(document.activeElement?.tagName).toBe("INPUT");
    online.unmount();
  });

  test("the room texts exist in Vietnamese too", () => {
    expect(viText("exit", "room")).not.toBe("exit");
    expect(viText("clock.timeUp", "room")).not.toBe("clock.timeUp");
    expect(viText("clock.timeUp", "room")).not.toBe("Time is up");
  });

  test("the Part switch and number bar stay reachable by keyboard", async () => {
    const user = userEvent.setup();
    openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Part 2" })).toBeInTheDocument();
    });
    screen.getByRole("button", { name: "Part 1" }).focus();
    await user.tab();
    expect(screen.getByRole("button", { name: "Part 2" })).toHaveFocus();
    await user.keyboard("{Enter}");
    await screen.findByRole("heading", { name: "Part 2" });
  });
});

test("a state the client does not know is shown as Other", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  openRoom({ gateway, state: "mystery" as never, remainingMs: 1000 });
  expect(await screen.findByText("Other")).toBeInTheDocument();
  expect(screen.queryAllByRole("textbox")).toHaveLength(0);
});
