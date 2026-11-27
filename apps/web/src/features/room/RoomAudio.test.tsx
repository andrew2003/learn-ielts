import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import "../../test/idb";
import { ATTEMPT_ID, questionId } from "../../test/fake-practice";
import {
  USER,
  contextHolder,
  openRoom,
  release,
  setVisibility,
  until,
} from "../../test/room-harness";
import { putAudio } from "./audio/store";
import { getAudio } from "./audio/store";

const EVENTS = `POST /api/v1/attempts/${ATTEMPT_ID}/events`;
const start = () => screen.getByRole("button", { name: "Start" });
const input = (n: number) =>
  screen.getByRole("textbox", { name: new RegExp(`^Question ${String(n)}\\b`) });

afterEach(() => {
  vi.restoreAllMocks();
  window.dispatchEvent(new Event("online"));
  Reflect.deleteProperty(navigator, "wakeLock");
  Reflect.deleteProperty(navigator, "mediaSession");
});

async function startExam(options: Parameters<typeof openRoom>[0] = {}) {
  const user = userEvent.setup();
  const rig = openRoom({ state: "sound_check", remainingMs: 1_800_000, ...options });
  await screen.findByRole("heading", { name: "Sound check" });
  await waitFor(() => {
    expect(screen.getAllByText("Ready")).toHaveLength(4);
  });
  await user.click(screen.getByRole("button", { name: "I can hear the sound" }));
  await user.click(start());
  await screen.findByRole("heading", { name: "Part 1" });
  await until(() => (contextHolder.current?.scheduled.length ?? 0) > 0);
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 30));
  });
  return { rig, user };
}

describe("sound check and start", () => {
  test("f03_r08_start_is_refused_until_all_audio_is_loaded", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "sound_check", remainingMs: 1_800_000, slowParts: [3] });
    await screen.findByRole("heading", { name: "Sound check" });
    await user.click(screen.getByRole("button", { name: "I can hear the sound" }));
    await screen.findByText(/Audio is still loading: Part 3, \d+%/);
    expect(start()).toHaveAttribute("aria-disabled", "true");
    await user.click(start());
    expect(rig.gateway.practice.attempt().events).toEqual([]);
    expect(document.activeElement).toHaveTextContent(/Part 3, \d+%/);
    expect(screen.getByRole("progressbar", { name: "Part 3" })).toBeInTheDocument();

    act(() => {
      release(3);
    });
    await waitFor(() => {
      expect(screen.getAllByText("Ready")).toHaveLength(4);
    });
    expect(start()).not.toHaveAttribute("aria-disabled");
    await user.click(start());
    await screen.findByRole("heading", { name: "Part 1" });
    expect(rig.gateway.practice.attempt().events.map((e) => e.type)).toEqual([
      "sound_check_passed",
      "audio_ready",
      "exam_started",
    ]);
    const seqs = rig.gateway.practice.attempt().events.map((e) => e.seq);
    expect(seqs).toEqual([...seqs].sort((a, b) => a - b));
    expect(new Set(seqs).size).toBe(3);
    expect(rig.gateway.practice.attempt().state).toBe("listening");
    await until(() => (contextHolder.current?.scheduled.length ?? 0) > 0);
    expect(contextHolder.current?.scheduled.length).toBeGreaterThan(0);
  });

  test("f03_r08_a_refused_exam_start_plays_no_audio_and_offers_a_retry", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "sound_check", remainingMs: 1_800_000 });
    await screen.findByRole("heading", { name: "Sound check" });
    await waitFor(() => {
      expect(screen.getAllByText("Ready")).toHaveLength(4);
    });
    await user.click(screen.getByRole("button", { name: "I can hear the sound" }));
    rig.gateway.script(EVENTS, "ok", "ok", { status: 409, code: "INVALID_TRANSITION" });
    await user.click(start());
    await screen.findByText("The exam could not start. Try again.");
    expect(contextHolder.current?.scheduled ?? []).toEqual([]);
    expect(screen.getByRole("heading", { name: "Sound check" })).toBeInTheDocument();
    expect(rig.gateway.practice.attempt().state).toBe("sound_check");

    await user.click(start());
    await screen.findByRole("heading", { name: "Part 1" });
    await until(() => (contextHolder.current?.scheduled.length ?? 0) > 0);
    expect(contextHolder.current?.scheduled.length).toBeGreaterThan(0);
    expect(screen.queryByText("The exam could not start. Try again.")).toBeNull();
  });

  test("f03_r08_a_server_without_events_plays_no_audio", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "sound_check", remainingMs: 1_800_000 });
    await screen.findByRole("heading", { name: "Sound check" });
    await waitFor(() => {
      expect(screen.getAllByText("Ready")).toHaveLength(4);
    });
    await user.click(screen.getByRole("button", { name: "I can hear the sound" }));
    const missing = { status: 404, code: "NOT_FOUND" };
    rig.gateway.script(EVENTS, missing, missing, missing);
    await user.click(start());
    await screen.findByText("The exam could not start. Try again.");
    expect(contextHolder.current?.scheduled ?? []).toEqual([]);
  });

  test("f02_r10_lease_lost_during_the_start_plays_no_audio", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "sound_check", remainingMs: 1_800_000 });
    await screen.findByRole("heading", { name: "Sound check" });
    await waitFor(() => {
      expect(screen.getAllByText("Ready")).toHaveLength(4);
    });
    await user.click(screen.getByRole("button", { name: "I can hear the sound" }));
    rig.gateway.practice.claimElsewhere();
    await user.click(start());
    await screen.findByRole("heading", { name: /Another tab or device took over/ });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(contextHolder.current?.scheduled ?? []).toEqual([]);
    expect(rig.gateway.count(EVENTS)).toBe(1);
  });

  test("an event retried offline stops when the room closes", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "sound_check", remainingMs: 1_800_000 });
    await screen.findByRole("heading", { name: "Sound check" });
    await waitFor(() => {
      expect(screen.getAllByText("Ready")).toHaveLength(4);
    });
    await user.click(screen.getByRole("button", { name: "I can hear the sound" }));
    rig.gateway.script(EVENTS, ...Array.from({ length: 20 }, () => "network" as const));
    await user.click(start());
    await until(() => rig.gateway.count(EVENTS) >= 1);
    rig.unmount();
    const sent = rig.gateway.count(EVENTS);
    await new Promise((resolve) => setTimeout(resolve, 2500));
    expect(rig.gateway.count(EVENTS)).toBe(sent);
    expect(contextHolder.current?.scheduled ?? []).toEqual([]);
  });

  test("start needs the sound confirmed and a network", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "sound_check", remainingMs: 1_800_000 });
    await screen.findByRole("heading", { name: "Sound check" });
    await waitFor(() => {
      expect(screen.getAllByText("Ready")).toHaveLength(4);
    });
    await user.click(start());
    expect(document.activeElement).toHaveTextContent(/I can hear the sound/);
    expect(rig.gateway.practice.attempt().events).toEqual([]);
    await user.click(screen.getByRole("button", { name: "I can hear the sound" }));
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    act(() => {
      window.dispatchEvent(new Event("offline"));
    });
    expect(start()).toHaveAttribute("aria-disabled", "true");
    await user.click(start());
    expect(document.activeElement).toHaveTextContent("There is no network connection.");
    expect(rig.gateway.practice.attempt().events).toEqual([]);
  });

  test("f03_r08_a_corrupt_part_shows_a_fixable_error_and_retry", async () => {
    const user = userEvent.setup();
    const { preloadEnv } = await import("./audio/preload");
    const { partBytes } = await import("../../test/room-harness");
    const rig = openRoom({ state: "sound_check", remainingMs: 1_800_000 });
    const real = preloadEnv.fetch;
    let wrong = true;
    preloadEnv.fetch = (url) =>
      wrong && url.includes("0002") ? Promise.resolve(new Response(partBytes(9))) : real(url);
    await screen.findByRole("heading", { name: "Sound check" });
    await screen.findByText("The audio of this part is damaged.");
    expect(rig.gateway.practice.attempt().state).toBe("sound_check");
    wrong = false;
    await user.click(screen.getByRole("button", { name: "Retry: Part 2" }));
    await waitFor(() => {
      expect(screen.getAllByText("Ready")).toHaveLength(4);
    });
  });

  test("the volume is remembered on this device", async () => {
    openRoom({ state: "sound_check", remainingMs: 1_800_000 });
    await screen.findByRole("heading", { name: "Sound check" });
    fireEvent.change(screen.getByLabelText("Volume"), { target: { value: "0.4" } });
    expect(localStorage.getItem("learn-ielts:room-volume")).toBe("0.4");
  });

  test("audio older than 7 days is removed when the room opens", async () => {
    await putAudio(USER, "stale-sha", new ArrayBuffer(10), Date.now() - 8 * 24 * 3600 * 1000);
    openRoom({ state: "sound_check", remainingMs: 1_800_000 });
    await screen.findByRole("heading", { name: "Sound check" });
    await until(() => false, 150);
    expect(await getAudio(USER, "stale-sha")).toBeNull();
  });
});

describe("during the exam", () => {
  test("f02_r16_no_play_pause_or_seek_control_exists_during_the_exam", async () => {
    const handler = vi.fn();
    Object.defineProperty(navigator, "mediaSession", {
      value: { setActionHandler: handler },
      configurable: true,
    });
    await startExam();
    await screen.findByRole("slider");
    expect(document.querySelectorAll("audio, video")).toHaveLength(0);
    const sliders = screen.getAllByRole("slider");
    expect(sliders.map((s) => s.getAttribute("type"))).toEqual(["range"]);
    expect(sliders[0]).toHaveAccessibleName("Volume");
    const names = screen
      .getAllByRole("button")
      .map((b) => b.getAttribute("aria-label") ?? b.textContent);
    expect(names.filter((n) => /\bplay\b|pause|seek|speed|replay|rewind|forward/i.test(n))).toEqual(
      [],
    );
    expect(handler).not.toHaveBeenCalled();
  });

  test("f02_r16_end_of_audio_sends_audio_ended_and_shows_the_review_banner", async () => {
    const { rig } = await startExam();
    await act(async () => {
      contextHolder.current?.advance(250);
      await new Promise((resolve) => setTimeout(resolve, 600));
    });
    await screen.findByText("You have 2 minutes to check your answers.");
    expect(
      rig.gateway.practice.attempt().events.filter((e) => e.type === "audio_ended"),
    ).toHaveLength(1);
    expect(rig.gateway.practice.attempt().state).toBe("review_2min");
    expect(screen.getByRole("timer").textContent).toMatch(/^0[12]:\d\d$/);
    await new Promise((resolve) => setTimeout(resolve, 600));
    expect(
      rig.gateway.practice.attempt().events.filter((e) => e.type === "audio_ended"),
    ).toHaveLength(1);
  });

  test("f02_r09_interruption_suspends_the_audio_and_resume_continues_at_the_same_place", async () => {
    const { rig } = await startExam();
    const context = contextHolder.current;
    expect(context?.state).toBe("running");
    context?.advance(20.1);
    rig.gateway.practice.setState("interrupted");
    act(() => {
      window.dispatchEvent(new Event("online"));
    });
    await screen.findByText("Connection lost. The exam clock is paused.");
    await waitFor(() => {
      expect(context?.state).toBe("suspended");
    });
    context?.advance(30);
    rig.gateway.practice.setState("listening");
    act(() => {
      window.dispatchEvent(new Event("online"));
    });
    await waitFor(() => {
      expect(context?.state).toBe("running");
    });
    expect(screen.queryByText("Connection lost. The exam clock is paused.")).toBeNull();
    context?.advance(5);
    act(() => {
      window.dispatchEvent(new Event("online"));
    });
    await waitFor(() => {
      const beats = rig.gateway.practice.attempt().heartbeats;
      expect(beats.at(-1)?.audio_pos_ms).toBeGreaterThanOrEqual(24_900);
      expect(beats.at(-1)?.audio_pos_ms).toBeLessThan(26_000);
    });
  });

  test("f02_r10_lease_lost_stops_the_audio_and_continue_here_resumes_at_the_known_position", async () => {
    const { rig, user } = await startExam();
    const context = contextHolder.current;
    if (context === null) {
      throw new Error("no context");
    }
    const sounding = () => context.sources.filter((s) => s.started !== null && !s.stopped);
    expect(sounding().length).toBeGreaterThan(0);
    rig.gateway.practice.claimElsewhere();
    act(() => {
      window.dispatchEvent(new Event("online"));
    });
    await screen.findByRole("heading", { name: /Another tab or device took over/ });
    await waitFor(() => {
      expect(sounding()).toHaveLength(0);
    });
    expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();

    rig.gateway.practice.attempt().audioPosMs = 20_000;
    const before = context.scheduled.length;
    await user.click(screen.getByRole("button", { name: "Continue here" }));
    const button = await screen.findByRole("button", { name: "Continue" });
    await waitFor(() => {
      expect(button).not.toHaveAttribute("aria-disabled");
    });
    expect(context.scheduled.length).toBe(before);
    await user.click(button);
    await until(() => context.scheduled.length > before);
    expect(context.scheduled[before]?.offset).toBeCloseTo(20, 3);
    expect(sounding().length).toBeGreaterThan(0);
  });

  test("f02_r10_already_submitted_in_the_middle_stops_the_audio", async () => {
    const { rig } = await startExam();
    const context = contextHolder.current;
    if (context === null) {
      throw new Error("no context");
    }
    const sounding = () => context.sources.filter((s) => s.started !== null && !s.stopped);
    expect(sounding().length).toBeGreaterThan(0);
    rig.gateway.practice.setState("submitted");
    act(() => {
      window.dispatchEvent(new Event("online"));
    });
    await screen.findByRole("heading", { name: "Time is up or the exam was submitted." });
    await waitFor(() => {
      expect(sounding()).toHaveLength(0);
    });
  });

  test("a browser that suspends the sound shows a button to continue", async () => {
    const { user } = await startExam();
    const context = contextHolder.current;
    if (context === null) {
      throw new Error("no context");
    }
    context.refuseResume = true;
    act(() => {
      context.browserSuspends();
    });
    await user.click(
      await screen.findByRole("button", { name: "Sound stopped. Press to continue" }),
    );
    expect(
      screen.getByRole("button", { name: "Sound stopped. Press to continue" }),
    ).toBeInTheDocument();
    context.refuseResume = false;
    await user.click(screen.getByRole("button", { name: "Sound stopped. Press to continue" }));
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Sound stopped. Press to continue" })).toBeNull();
    });
    expect(context.state).toBe("running");
  });

  test("f03_r09_reload_in_the_middle_offers_continue_at_the_known_position", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "listening", remainingMs: 600_000, audioPosMs: 95_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    const button = await screen.findByRole("button", { name: "Continue" });
    await waitFor(() => {
      expect(button).not.toHaveAttribute("aria-disabled");
    });
    await user.click(button);
    await until(() => (contextHolder.current?.scheduled.length ?? 0) > 0);
    const first = contextHolder.current?.scheduled[0];
    expect(first?.offset).toBeCloseTo(35, 3);
    expect(first?.duration).toBeCloseTo(25, 3);
    expect(rig.gateway.practice.attempt().events).toEqual([]);
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
    });
  });

  test("f03_r08_wake_lock_is_requested_and_failure_is_ignored", async () => {
    const release = vi.fn().mockResolvedValue(undefined);
    const request = vi.fn().mockResolvedValue({ release });
    Object.defineProperty(navigator, "wakeLock", { value: { request }, configurable: true });
    await startExam();
    await waitFor(() => {
      expect(request).toHaveBeenCalledWith("screen");
    });
    const calls = request.mock.calls.length;
    request.mockRejectedValue(new Error("denied"));
    act(() => {
      setVisibility("visible");
    });
    await waitFor(() => {
      expect(request.mock.calls.length).toBeGreaterThan(calls);
    });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("t1_58_no_secret_in_logs_or_urls", async () => {
    const logged: string[] = [];
    for (const method of ["log", "info", "warn", "error", "debug"] as const) {
      vi.spyOn(console, method).mockImplementation((...args: unknown[]) => {
        logged.push(args.map((a) => (typeof a === "string" ? a : JSON.stringify(a))).join(" "));
      });
    }
    const { rig, user } = await startExam();
    await user.type(input(1), "my private answer");
    setVisibility("hidden");
    await until(() => rig.gateway.practice.attempt().stored.length === 1);
    const secrets = [
      "lease-token",
      "media.test",
      "0192f9a0-7c3e-7b52-9a10-3d5e8f3c000",
      "my private answer",
    ];
    for (const secret of secrets) {
      expect(logged.join("\n")).not.toContain(secret);
      expect(rig.router.state.location.pathname + rig.router.state.location.search).not.toContain(
        secret,
      );
      expect(window.location.href).not.toContain(secret);
      expect(JSON.stringify(Object.entries(localStorage))).not.toContain(secret);
    }
    expect(rig.router.state.location.pathname).toBe(`/exam/${ATTEMPT_ID}`);
    expect(questionId(1)).toBeDefined();
  });
});
