import { act, fireEvent, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import "../../test/idb";
import { LOCALE_FILES } from "../../i18n/setup";
import { ATTEMPT_ID, questionId } from "../../test/fake-practice";
import { openRoom, setVisibility } from "../../test/room-harness";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const input = (n: number) =>
  screen.getByRole("textbox", { name: new RegExp(`^Question ${String(n)}\\b`) });

beforeEach(() => {
  vi.useFakeTimers({
    toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date", "performance"],
    now: new Date("2026-11-27T10:00:00Z"),
  });
});
afterEach(() => {
  vi.useRealTimers();
});

async function ready(): Promise<void> {
  await vi.waitFor(
    () => {
      expect(screen.getByRole("heading", { name: "Part 1" })).toBeInTheDocument();
    },
    { timeout: 5000 },
  );
}

const clockText = () => screen.getByRole("timer").textContent;

describe("room clock", () => {
  test("f02_r17_clock_follows_the_server_not_the_device", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 120_000 });
    await ready();
    await vi.waitFor(() => {
      expect(clockText()).toMatch(/^0[12]:\d\d$/);
    });
    vi.setSystemTime(Date.now() + 3_600_000);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });
    expect(["01:30", "01:29", "01:28"]).toContain(clockText());
    rig.gateway.practice.setRemaining(80_000);
    await act(async () => {
      fireEvent(window, new Event("online"));
      await vi.advanceTimersByTimeAsync(1500);
    });
    expect(["01:19", "01:18", "01:20"]).toContain(clockText());
  });

  test("f02_r17_clock_is_not_a_live_region_and_announces_at_marks", async () => {
    openRoom({ state: "listening", remainingMs: 602_000 });
    await ready();
    const timer = screen.getByRole("timer");
    expect(timer.closest("[aria-live]")).toBeNull();
    expect(timer).not.toHaveAttribute("aria-live");
    const live = screen
      .getAllByRole("status")
      .find((element) => element.getAttribute("aria-live") === "polite");
    const seen = new Set<string>();
    for (let second = 0; second < 6; second += 1) {
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
      seen.add(live?.textContent ?? "");
    }
    expect([...seen].filter((text) => text !== "")).toEqual(["10 minutes left"]);
  });

  test("f02_r09_time_up_polls_until_the_server_closes_the_attempt", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 3000 });
    await ready();
    // The submit that goes out at time up never gets through, so only the poll can learn the end.
    rig.gateway.script(
      `POST /api/v1/attempts/${ATTEMPT_ID}/submit`,
      ...Array.from({ length: 40 }, () => ({ status: 503, code: "UNAVAILABLE" })),
    );
    fireEvent.change(input(1), { target: { value: "last" } });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4000);
    });
    expect(clockText()).toBe("Time is up");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1500);
    });
    await vi.waitFor(() => {
      expect(rig.gateway.practice.valueOf(questionId(1))).toBe("last");
    });
    const polls = () =>
      rig.gateway.calls.filter(
        (c) => c.method === "GET" && c.path === `/api/v1/attempts/${ATTEMPT_ID}`,
      ).length;
    const before = polls();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(6100);
    });
    expect(polls()).toBeGreaterThanOrEqual(before + 2);
    rig.gateway.practice.setState("expired");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3100);
    });
    await vi.waitFor(() => {
      expect(rig.router.state.location.pathname).toBe(`/attempts/${ATTEMPT_ID}/result`);
    });
  });
});

describe("room heartbeat", () => {
  test("f02_r20_heartbeat_every_10_seconds_and_at_once_when_visible", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 900_000 });
    await ready();
    const base = rig.gateway.practice.attempt().heartbeats.length;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(35_000);
    });
    expect(rig.gateway.practice.attempt().heartbeats.length - base).toBe(3);
    await act(async () => {
      setVisibility("hidden");
      await vi.advanceTimersByTimeAsync(300);
    });
    const afterHidden = rig.gateway.practice.attempt().heartbeats.length;
    await act(async () => {
      setVisibility("visible");
      await vi.advanceTimersByTimeAsync(600);
    });
    await vi.waitFor(() => {
      expect(rig.gateway.practice.attempt().heartbeats.length).toBe(afterHidden + 1);
    });
    const events = rig.gateway.practice.attempt().events.filter((e) => e.type.startsWith("tab_"));
    expect(events.map((e) => e.type)).toEqual(["tab_hidden", "tab_visible"]);
    expect(events[1]?.seq).toBeGreaterThan(events[0]?.seq ?? 0);
    rig.gateway.script(`POST /api/v1/attempts/${ATTEMPT_ID}/heartbeat`, {
      status: 404,
      code: "NOT_FOUND",
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(screen.getByRole("heading", { name: "Part 1" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("room leaving", () => {
  test("f02_r09_exit_asks_and_the_back_button_is_guarded", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 900_000 });
    await ready();
    const unload = () => {
      const event = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(unload()).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Exit" }));
    await vi.waitFor(() => {
      expect(screen.getByText("The clock keeps running while you are away.")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByRole("button", { name: "Stay" }));
    expect(rig.gateway.practice.attempt().leaves).toBe(0);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10);
    });
    await act(async () => {
      await rig.router.navigate("/library");
    });
    await vi.waitFor(() => {
      expect(screen.getByText("The clock keeps running while you are away.")).toBeInTheDocument();
    });
    expect(rig.router.state.location.pathname).toBe(`/exam/${ATTEMPT_ID}`);
    fireEvent.click(screen.getByRole("button", { name: "Leave" }));
    await vi.waitFor(() => {
      expect(rig.gateway.practice.attempt().leaves).toBe(1);
    });
    await vi.waitFor(() => {
      expect(rig.router.state.location.pathname).toBe("/library");
    });
  });

  test("beforeunload is guarded in review and not in the sound check", async () => {
    const review = openRoom({ state: "review_2min", remainingMs: 100_000 });
    await ready();
    const event = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    review.unmount();
    openRoom({ state: "sound_check" });
    await vi.waitFor(() => {
      expect(screen.getByRole("heading", { name: "Sound check" })).toBeInTheDocument();
    });
    const other = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(other);
    expect(other.defaultPrevented).toBe(false);
  });
});

describe("room chrome", () => {
  test("f02_r01_room_has_no_menu_switch_or_bottom_bar", async () => {
    openRoom({ state: "listening", remainingMs: 900_000 });
    await ready();
    expect(screen.queryAllByRole("navigation")).toHaveLength(0);
    expect(document.querySelectorAll("main")).toHaveLength(1);
    expect(screen.queryByRole("radiogroup")).toBeNull();
    expect(screen.queryByRole("link", { name: /account/i })).toBeNull();
    const text = JSON.stringify(
      LOCALE_FILES.filter((file) => file.namespace === "room").map((file) => file.content),
    );
    const plain = text.normalize("NFD").replace(/\p{M}/gu, "");
    expect(plain).not.toMatch(/real exam|ielts|thi that/i);
    const css = readFileSync(resolve(process.cwd(), "src/features/room/room.css"), "utf8");
    const fixed = [...css.matchAll(/(?:^|[\s;{])(?:min-)?width:\s*(\d+)px/g)].map((m) =>
      Number(m[1]),
    );
    expect(fixed.filter((px) => px > 360)).toEqual([]);
  });
});
