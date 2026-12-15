import { act, cleanup, renderHook, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import "../../../test/idb";
import { violationsIn } from "../../../test/a11y";
import { installFakeAudio } from "../../../test/fake-audio";
import type { FakeAudioControl } from "../../../test/fake-audio";
import { FakeGateway } from "../../../test/fake-gateway";
import { SECTION_ID, sentenceId } from "../../../test/fake-learning";
import { installFakeMicrophone } from "../../../test/fake-media-recorder";
import type { FakeMicrophone } from "../../../test/fake-media-recorder";
import { renderApp } from "../../../test/render-app";
import { i18n } from "../../../i18n/setup";
import { browserFamily } from "./MicGuide";
import { pickMimeType } from "./mime";
import { addTake } from "./takes";
import { MAX_RECORDING_MS, useRecorder } from "./use-recorder";

const en = i18n.getFixedT("en", "listening");
const page = `/listening/sections/${SECTION_ID}/shadowing`;
const FIRST = "The library opens at nine on weekdays.";

function gateway() {
  const g = new FakeGateway({ signedIn: true });
  g.learning.transcript = {
    section_id: SECTION_ID,
    audio: [
      {
        part: 1,
        url: "https://media.test/p1.mp3?sig=x",
        expires_at: "2099-01-01T00:00:00Z",
        duration_ms: 480_000,
      },
    ],
    sentences: [1, 2].map((n) => ({
      id: sentenceId(n),
      part: 1,
      index: n - 1,
      text: n === 1 ? FIRST : "Please bring your passport.",
      speaker: null,
      start_ms: 12_000 * n,
      end_ms: 12_000 * n + 3000,
      question_numbers: [n],
    })),
  };
  return g;
}

let mic: FakeMicrophone;
let audio: FakeAudioControl;
let revoked: string[];
let made: number;

function open(path = `${page}?sentence=${sentenceId(1)}`, g = gateway()) {
  const view = renderApp({ gateway: g, path, language: "en" });
  return { ...view, gateway: g };
}

async function record(user: ReturnType<typeof userEvent.setup>, label = en("shadow.record")) {
  await user.click(await screen.findByRole("button", { name: label }));
  await user.click(await screen.findByRole("button", { name: en("shadow.stop") }));
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  mic = installFakeMicrophone();
  audio = installFakeAudio();
  revoked = [];
  made = 0;
  URL.createObjectURL = () => `blob:take-${String((made += 1))}`;
  URL.revokeObjectURL = (url: string) => {
    revoked.push(url);
  };
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  mic.restore();
  audio.restore();
  Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
});

describe("recorder", () => {
  test("f03_r15_recorder_state_machine", async () => {
    const taken: number[] = [];
    const { result } = renderHook(() =>
      useRecorder(({ blob }) => {
        taken.push(blob.size);
      }),
    );
    expect(result.current.kind).toBe("idle");
    await act(async () => {
      await result.current.start();
    });
    expect(result.current.kind).toBe("recording");
    expect(mic.recorders[0]?.mime).toBe("audio/webm;codecs=opus");
    act(() => {
      result.current.stop();
    });
    expect(result.current.kind).toBe("recorded");
    expect(taken).toEqual([8]);
    expect(mic.trackStops()).toBe(1);
  });

  test("f03_r15_recorder_stops_by_itself_at_thirty_seconds", async () => {
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"],
    });
    const { result } = renderHook(() => useRecorder(() => undefined));
    await act(async () => {
      await result.current.start();
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(MAX_RECORDING_MS - 1);
    });
    expect(result.current.kind).toBe("recording");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2);
    });
    expect(result.current.kind).toBe("recorded");
    expect(mic.trackStops()).toBe(1);
  });

  test.each([
    ["NotAllowedError", "denied"],
    ["SecurityError", "denied"],
    ["NotFoundError", "no_device"],
    ["NotReadableError", "busy"],
  ])("f03_r15_recorder_maps_%s_to_%s", async (name, kind) => {
    mic.failWith = name;
    const { result } = renderHook(() => useRecorder(() => undefined));
    await act(async () => {
      await result.current.start();
    });
    expect(result.current.kind).toBe(kind);
    expect(mic.streams).toHaveLength(0);
  });

  test("f03_r15_recorder_unsupported_insecure_and_mime_choice", async () => {
    mic.supported = false;
    const first = renderHook(() => useRecorder(() => undefined));
    await act(async () => {
      await first.result.current.start();
    });
    expect(first.result.current.kind).toBe("unsupported");
    mic.supported = true;
    mic.types = [];
    await act(async () => {
      await first.result.current.start();
    });
    expect(first.result.current.kind).toBe("unsupported");
    mic.secure = false;
    await act(async () => {
      await first.result.current.start();
    });
    expect(first.result.current.kind).toBe("insecure");
    expect(mic.asked).toBe(0);
    expect(pickMimeType((m) => m === "audio/mp4")).toBe("audio/mp4");
    expect(pickMimeType((m) => m === "audio/webm")).toBe("audio/webm");
    expect(pickMimeType(() => false)).toBeNull();
    mic.secure = true;
    mic.types = ["audio/mp4", "audio/webm"];
    await act(async () => {
      await first.result.current.start();
    });
    expect(mic.recorders[0]?.mime).toBe("audio/mp4");
  });

  test("f03_r15_microphone_is_always_released", async () => {
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"],
    });
    // Unmount while recording.
    const first = renderHook(() => useRecorder(() => undefined));
    await act(async () => {
      await first.result.current.start();
    });
    first.unmount();
    expect(mic.trackStops()).toBe(1);

    // Page hidden for more than 30 seconds.
    const second = renderHook(() => useRecorder(() => undefined));
    await act(async () => {
      await second.result.current.start();
    });
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(29_000);
    });
    expect(second.result.current.kind).toBe("recording");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(second.result.current.kind).toBe("recorded");
    expect(mic.trackStops()).toBe(2);
    Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });

    // Error during recording.
    const third = renderHook(() => useRecorder(() => undefined));
    await act(async () => {
      await third.result.current.start();
    });
    act(() => {
      mic.recorders[2]?.fail();
    });
    expect(third.result.current.kind).toBe("busy");
    expect(mic.trackStops()).toBe(3);

    // Allowed after the page is gone.
    mic.hold = true;
    const fourth = renderHook(() => useRecorder(() => undefined));
    let started: Promise<void> = Promise.resolve();
    act(() => {
      started = fourth.result.current.start();
    });
    fourth.unmount();
    mic.hold = false;
    await act(async () => {
      mic.allow();
      await started;
    });
    expect(mic.trackStops()).toBe(4);
    expect(mic.recorders).toHaveLength(3);
  });

  test("f03_r15_takes_are_limited_to_three", () => {
    let takes = [] as ReturnType<typeof addTake>["kept"];
    const dropped: number[] = [];
    for (let id = 1; id <= 4; id += 1) {
      const next = addTake(takes, { id, url: `blob:${String(id)}`, durationMs: 1 });
      takes = next.kept;
      dropped.push(...next.dropped.map((take) => take.id));
    }
    expect(takes.map((take) => take.id)).toEqual([2, 3, 4]);
    expect(dropped).toEqual([1]);
  });
});

describe("page", () => {
  test("f03_r15_denied_microphone_shows_a_guide", async () => {
    const user = userEvent.setup();
    Object.defineProperty(navigator, "userAgent", {
      value: "Mozilla/5.0 Chrome/130 Safari/537",
      configurable: true,
    });
    expect(browserFamily(navigator.userAgent)).toBe("chrome");
    expect(browserFamily("Mozilla/5.0 Firefox/130")).toBe("firefox");
    expect(browserFamily("Mozilla/5.0 Version/17 Safari/605")).toBe("safari");
    open();
    mic.failWith = "NotAllowedError";
    await user.click(await screen.findByRole("button", { name: en("shadow.record") }));
    expect(await screen.findByText(en("shadow.mic.denied.title"))).toBeInTheDocument();
    const steps = screen
      .getAllByRole("listitem")
      .filter((li) => li.closest("ol:not(.shadow-steps)"));
    expect(steps.map((li) => li.textContent)).toEqual([
      en("shadow.mic.steps.chrome.1"),
      en("shadow.mic.steps.chrome.2"),
      en("shadow.mic.steps.chrome.3"),
    ]);
    expect(screen.getByRole("button", { name: en("shadow.playModel") })).toBeEnabled();
    mic.failWith = null;
    await user.click(screen.getByRole("button", { name: en("shadow.mic.retry") }));
    expect(await screen.findByRole("button", { name: en("shadow.stop") })).toBeInTheDocument();
    expect(mic.asked).toBe(2);
  });

  test("f03_r15_other_failures_have_their_own_state", async () => {
    const user = userEvent.setup();
    open();
    mic.failWith = "NotFoundError";
    await user.click(await screen.findByRole("button", { name: en("shadow.record") }));
    expect(await screen.findByText(en("shadow.mic.no_device.title"))).toBeInTheDocument();
    mic.failWith = "NotReadableError";
    await user.click(screen.getByRole("button", { name: en("shadow.mic.retry") }));
    expect(await screen.findByText(en("shadow.mic.busy.title"))).toBeInTheDocument();
    mic.failWith = null;
    mic.secure = false;
    await user.click(screen.getByRole("button", { name: en("shadow.mic.retry") }));
    expect(await screen.findByText(en("shadow.mic.insecure.title"))).toBeInTheDocument();
    mic.secure = true;
    mic.supported = false;
    cleanup();
    open();
    await user.click(await screen.findByRole("button", { name: en("shadow.record") }));
    expect(await screen.findByText(en("shadow.mic.unsupported.title"))).toBeInTheDocument();
    expect(screen.getByRole("link", { name: en("shadow.mic.toTool") })).toHaveAttribute(
      "href",
      `/listening/sections/${SECTION_ID}`,
    );
  });

  test("f03_r15_takes_stay_in_memory_and_are_limited", async () => {
    const user = userEvent.setup();
    const view = open();
    await record(user);
    expect(screen.getByText(en("shadow.privacy"))).toBeInTheDocument();
    expect(screen.queryByText(en("shadow.headphones"))).toBeNull();
    for (let again = 0; again < 3; again += 1) {
      await record(user, en("shadow.recordAgain"));
    }
    const list = await screen.findByRole("list", { name: en("shadow.takes") });
    await waitFor(() => {
      expect(
        within(list).getAllByRole("button", { name: new RegExp(`^${en("shadow.remove")}`) }),
      ).toHaveLength(3);
    });
    expect(revoked).toEqual(["blob:take-1"]);
    expect(
      JSON.stringify(Object.entries(localStorage)) + JSON.stringify(Object.entries(sessionStorage)),
    ).not.toContain("blob:");
    for (const database of await indexedDB.databases()) {
      expect(database.name ?? "").not.toMatch(/take|record|audio/i);
    }
    const sent = view.gateway.calls.filter((call) => call.method !== "GET");
    expect(sent).toEqual([]);
    cleanup();
    expect(revoked.sort()).toEqual(["blob:take-1", "blob:take-2", "blob:take-3", "blob:take-4"]);
    expect(mic.trackStops()).toBe(mic.streams.length);
  });

  test("f03_r15_compare_plays_model_then_take_and_shows_no_score", async () => {
    const user = userEvent.setup();
    open();
    await record(user);
    await user.click(await screen.findByRole("button", { name: /Play the model, then the/ }));
    await waitFor(() => {
      expect(audio.elements).toHaveLength(1);
      expect(audio.elements[0]?.paused).toBe(false);
    });
    expect(audio.elements[0]?.currentTime).toBeCloseTo(12);
    expect(screen.getByText(en("shadow.playing.both_model"))).toBeInTheDocument();
    audio.elements[0]?.at(15.01);
    await waitFor(() => {
      expect(audio.elements).toHaveLength(2);
    });
    expect(audio.elements[1]?.src).toBe("blob:take-1");
    expect(audio.elements[1]?.paused).toBe(false);
    expect(audio.elements[0]?.paused).toBe(true);
    expect(screen.getByText(en("shadow.playing.both_take"))).toBeInTheDocument();
    audio.elements[1]?.emit("ended");
    await waitFor(() => {
      expect(screen.queryByText(en("shadow.playing.both_take"))).toBeNull();
    });
    const main = screen.getByRole("main");
    expect(main.textContent).not.toMatch(/%|\bscore:|out of|\/\s*100/i);
    expect(within(main).getByText(en("shadow.noScore"))).toBeInTheDocument();
  });

  test("f03_r15_the_model_is_not_played_while_recording", async () => {
    const user = userEvent.setup();
    open();
    await user.click(await screen.findByRole("button", { name: en("shadow.record") }));
    await screen.findByRole("button", { name: en("shadow.stop") });
    expect(screen.getByRole("button", { name: en("shadow.playModel") })).toBeDisabled();
    expect(screen.getByRole("timer")).toBeInTheDocument();
    expect(screen.getByRole("meter")).toBeInTheDocument();
  });

  test("f03_r15_headphone_hint_before_the_first_recording_and_pick_by_list", async () => {
    const user = userEvent.setup();
    const view = open(page);
    expect(await screen.findByText(en("shadow.pick"))).toBeInTheDocument();
    expect(screen.queryByText(en("shadow.headphones"))).toBeNull();
    await user.click(screen.getByRole("button", { name: "Please bring your passport." }));
    expect(view.router.state.location.search).toBe(`?sentence=${sentenceId(2)}`);
    expect(screen.getByText(en("shadow.headphones"))).toBeInTheDocument();
  });

  test("f03_r15_no_transcript_and_states_and_axe", async () => {
    const g = gateway();
    g.delayMs = 30;
    const first = open(`${page}?sentence=${sentenceId(1)}`, g);
    expect(await violationsIn(first.container)).toEqual([]);
    await screen.findByRole("button", { name: en("shadow.record") });
    expect(await violationsIn(first.container)).toEqual([]);
    cleanup();
    const none = gateway();
    none.learning.transcriptFailure = { status: 404, code: "NO_TRANSCRIPT" };
    open(page, none);
    expect(await screen.findByText(en("gate.noTranscript"))).toBeInTheDocument();
  });
});
