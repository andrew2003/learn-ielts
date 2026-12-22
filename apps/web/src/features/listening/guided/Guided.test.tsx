import "../../../test/idb";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { i18n } from "../../../i18n/setup";
import { violationsIn } from "../../../test/a11y";
import { GUIDED_ID, makeGuided } from "../../../test/fake-daily";
import { DEFAULT_ME, FakeGateway } from "../../../test/fake-gateway";
import { renderApp } from "../../../test/render-app";

const gt = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "guided")(key, values);
const button = (name: string) => screen.getByRole("button", { name });
const PATH = `/listening/guided?session=${GUIDED_ID}`;
const POST = "POST /api/v1/guided-sessions";

const KEYWORDS = [
  {
    headword: "deposit",
    meaning: { vi: "tien dat coc", en: "money paid in advance" },
    card_id: null,
  },
  { headword: "lease", meaning: { vi: "hop dong thue", en: "a rental contract" }, card_id: null },
  {
    headword: "rent",
    meaning: { vi: "tien thue", en: "money paid to use a home" },
    card_id: "0192e1b4-2a6d-7c80-8f44-6b7a9c0d9999",
  },
];

function served(overrides: Parameters<typeof makeGuided>[0] = {}): FakeGateway {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.daily.guided = makeGuided({ keywords: KEYWORDS, ...overrides });
  return gateway;
}

/** The test the guided session points at, with question groups in two parts. */
function withTest(gateway: FakeGateway): FakeGateway {
  const guided = gateway.daily.guided;
  if (guided === null) {
    throw new Error("no guided session");
  }
  const group = (position: number, part: number) => ({
    position,
    part,
    first_question: position,
    last_question: position,
    question_type: null,
  });
  gateway.content.addTest(
    DEFAULT_ME.id,
    { id: guided.test_id },
    {
      sections: [
        {
          id: guided.section_id,
          skill: "listening",
          complete: true,
          exam_allowed: true,
          reasons: [],
          groups: [group(1, 1), group(2, 1), group(3, 2)],
        },
      ],
    },
  );
  return gateway;
}

const cards = (gateway: FakeGateway) =>
  gateway.calls.filter((call) => call.method === "POST" && call.path === "/api/v1/cards");
const stepHeading = (step: string) =>
  screen.findByRole("heading", { level: 2, name: gt(`step.${step}`) });

function setOnline(value: boolean) {
  Object.defineProperty(navigator, "onLine", { configurable: true, value });
  window.dispatchEvent(new Event(value ? "online" : "offline"));
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  setOnline(true);
});

describe("guided listening", () => {
  test("f03_r01_starts_once_and_puts_the_session_in_the_address", async () => {
    const gateway = served();
    const view = renderApp({ path: "/listening/guided", gateway });
    await stepHeading("keywords");
    expect(gateway.count(POST)).toBe(1);
    expect(view.router.state.location.search).toBe(`?session=${GUIDED_ID}`);
    expect(screen.getByText(gt("stepOf", { current: 1, total: 5 }))).toBeVisible();
    expect(screen.getByText(i18n.getFixedT("en", "home")("reason.NEXT_PART"))).toBeVisible();
    expect(screen.getByText(gt("keywords.credit"))).toBeVisible();
    expect(screen.getByText("deposit")).toBeVisible();
    expect(screen.getByText("money paid in advance")).toBeVisible();
    expect(await violationsIn(view.container)).toEqual([]);
  });

  test("f03_r01_reload_returns_to_saved_step", async () => {
    const gateway = served({
      step: "diagnose",
      attempt_id: "0192f9a0-0000-7000-8000-000000000001",
    });
    renderApp({ path: PATH, gateway });
    await stepHeading("diagnose");
    expect(gateway.count(POST)).toBe(0);
    expect(screen.getByRole("link", { name: gt("diagnose.open") })).toHaveAttribute(
      "href",
      "/attempts/0192f9a0-0000-7000-8000-000000000001/diagnosis",
    );
  });

  test("f03_r01_the_steps_lead_to_the_finish", async () => {
    const user = userEvent.setup();
    const gateway = served({
      step: "fix",
      attempt_id: "0192f9a0-0000-7000-8000-000000000001",
      previous: { correct: 6, total: 10 },
      result: { correct: 8, total: 10 },
    });
    gateway.learning.level = { level: 1, open_part: 2, reason: "DEFAULT_LEVEL", placed_at: null };
    renderApp({ path: PATH, gateway });
    await stepHeading("fix");
    const section = gateway.daily.guided?.section_id ?? "";
    expect(screen.getByRole("link", { name: gt("fix.dictation") })).toHaveAttribute(
      "href",
      `/listening/sections/${section}/dictation`,
    );
    await user.click(button(gt("next")));
    await stepHeading("wrap_up");
    await waitFor(() => {
      expect(document.activeElement).toHaveTextContent(gt("step.wrap_up"));
    });
    expect(screen.getByText(gt("result", { correct: 8, total: 10 }))).toBeVisible();
    expect(screen.getByText(gt("wrap.previous", { correct: 6, total: 10 }))).toBeVisible();
    expect(await screen.findByText(gt("wrap.partOpen", { part: 2 }))).toBeVisible();
    await user.click(button(gt("wrap.finish")));
    expect(await screen.findByText(gt("finished.title"))).toBeVisible();
    expect(gateway.daily.guidedPatches.map((patch) => patch.body)).toEqual([
      { step: "wrap_up" },
      { finished: true },
    ]);
    expect(gateway.daily.guidedPatches.map((patch) => patch.ifMatch)).toEqual(['"1"', '"2"']);
  });

  test("f03_r01_a_stale_step_shows_what_the_server_has", async () => {
    const user = userEvent.setup();
    const gateway = served();
    renderApp({ path: PATH, gateway });
    await stepHeading("keywords");
    if (gateway.daily.guided !== null) {
      gateway.daily.guided.step = "fix";
    }
    gateway.daily.guidedVersion = 7;
    await user.click(button(gt("next")));
    await stepHeading("fix");
    expect(screen.getByText(gt("problem.changed"))).toBeVisible();
  });

  test("f03_r23_clock_over_time_only_reminds", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = served();
    renderApp({ path: PATH, gateway });
    await stepHeading("keywords");
    expect(screen.queryByText(gt("clock.over"))).not.toBeInTheDocument();
    await act(() => vi.advanceTimersByTimeAsync(3 * 60_000 + 1_000));
    expect(screen.getByText(gt("clock.over"))).toBeVisible();
    expect(screen.getByRole("heading", { level: 2, name: gt("step.keywords") })).toBeVisible();
    expect(button(gt("next"))).toBeEnabled();
    expect(gateway.daily.guidedPatches).toHaveLength(0);
  });

  test("f03_r23_the_clock_survives_leaving_the_page", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gateway = served();
    const view = renderApp({ path: PATH, gateway });
    await stepHeading("keywords");
    await act(() => vi.advanceTimersByTimeAsync(2 * 60_000));
    view.unmount();
    renderApp({ path: PATH, gateway });
    await stepHeading("keywords");
    await act(() => vi.advanceTimersByTimeAsync(61_000));
    expect(screen.getByText(gt("clock.over"))).toBeVisible();
  });

  test("f07_r11_new_words_added_only_when_wanted", async () => {
    const user = userEvent.setup();
    const gateway = served();
    gateway.script("POST /api/v1/cards", { status: 500, code: "INTERNAL" });
    renderApp({ path: PATH, gateway });
    await stepHeading("keywords");
    expect(screen.getByText(gt("keywords.known"))).toBeVisible();
    const lesson = within(screen.getByRole("main"));
    expect(lesson.getAllByRole("button", { name: /^Add / })).toHaveLength(2);
    expect(cards(gateway)).toHaveLength(0);
    await user.click(screen.getByRole("checkbox", { name: gt("keywords.auto") }));
    await waitFor(() => {
      expect(cards(gateway)).toHaveLength(2);
    });
    expect(cards(gateway).map((call) => (call.body as { headword: string }).headword)).toEqual([
      "deposit",
      "lease",
    ]);
    expect(button(gt("next"))).toBeEnabled();
    await user.click(
      await screen.findByRole("button", { name: gt("keywords.add", { word: "deposit" }) }),
    );
    await waitFor(() => {
      expect(cards(gateway)).toHaveLength(3);
    });
    expect(cards(gateway)[2]?.key).toBe(cards(gateway)[0]?.key);
    await waitFor(() => {
      expect(lesson.queryByRole("button", { name: /^Add / })).not.toBeInTheDocument();
    });
    expect(localStorage.getItem(`learn-ielts.auto-add.${DEFAULT_ME.id}`)).toBe("on");
    const stored = [localStorage, sessionStorage].flatMap((store) =>
      Array.from({ length: store.length }, (_, index) => store.getItem(store.key(index) ?? "")),
    );
    expect(stored.join(" ")).not.toMatch(/tien|money paid/);
  });

  test("f03_r01_attempt_reported_before_room", async () => {
    const user = userEvent.setup();
    const gateway = withTest(served({ step: "listen" }));
    const view = renderApp({ path: PATH, gateway });
    await stepHeading("listen");
    const patch = `PATCH /api/v1/guided-sessions/${GUIDED_ID}`;
    gateway.script(patch, { status: 500, code: "INTERNAL" });
    await user.click(button(gt("listen.start")));
    expect(await screen.findByText(gt("problem.failed"))).toBeVisible();
    expect(gateway.practice.createBodies).toHaveLength(1);
    expect(gateway.practice.createBodies[0]).toMatchObject({
      mode: "practice",
      target: { type: "question_groups", positions: [1, 2] },
      options: { reveal: "at_end" },
    });
    expect(view.router.state.location.pathname).toBe("/listening/guided");
    await user.click(button(gt("listen.start")));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toMatch(/^\/practice\//);
    });
    expect(gateway.practice.createBodies).toHaveLength(1);
    const attempt = view.router.state.location.pathname.split("/").at(-1);
    expect(gateway.daily.guided?.attempt_id).toBe(attempt);
  });

  test("f03_r01_waits_for_the_result_and_then_moves_on", async () => {
    const user = userEvent.setup();
    const gateway = served({ step: "listen", attempt_id: "0192f9a0-0000-7000-8000-000000000001" });
    renderApp({ path: PATH, gateway });
    await stepHeading("listen");
    expect(screen.getByRole("link", { name: gt("listen.continue") })).toHaveAttribute(
      "href",
      "/practice/0192f9a0-0000-7000-8000-000000000001",
    );
    expect(screen.queryByRole("button", { name: gt("next") })).not.toBeInTheDocument();
    if (gateway.daily.guided !== null) {
      gateway.daily.guided.result = { correct: 7, total: 10 };
    }
    await user.click(button(gt("listen.check")));
    expect(await screen.findByText(gt("result", { correct: 7, total: 10 }))).toBeVisible();
    await user.click(button(gt("next")));
    await stepHeading("diagnose");
  });

  test("f03_r01_no_content_offers_upload", async () => {
    const user = userEvent.setup();
    const gateway = served();
    gateway.daily.guided = null;
    const view = renderApp({ path: "/listening/guided", gateway });
    await user.click(await screen.findByRole("button", { name: gt("noContent.upload") }));
    expect(view.router.state.location.pathname).toBe("/import");
  });

  test("f03_r01_exam_open_hides_keywords", async () => {
    const gateway = served();
    gateway.daily.examOpen = true;
    renderApp({ path: PATH, gateway });
    expect(await screen.findByText(gt("locked"))).toBeVisible();
    expect(screen.queryByText("money paid in advance")).not.toBeInTheDocument();
  });

  test("f03_r01_other_users_session_not_found", async () => {
    const gateway = served();
    renderApp({ path: "/listening/guided?session=0192e1b4-2a6d-7c80-8f44-6b7a9c0d0000", gateway });
    expect(await screen.findByText(gt("notFound"))).toBeVisible();
    expect(gateway.count(POST)).toBe(0);
  });

  test("f03_r01_the_shell_offers_the_way_back", async () => {
    const user = userEvent.setup();
    const gateway = served();
    const view = renderApp({ path: PATH, gateway });
    await stepHeading("keywords");
    await act(() => view.router.navigate("/library"));
    await user.click(
      await screen.findByRole("link", { name: i18n.getFixedT("en", "home")("bar.guided") }),
    );
    expect(view.router.state.location.search).toBe(`?session=${GUIDED_ID}`);
  });

  test.each(["/listening/guided", PATH])(
    "f03_r01_offline_says_so_instead_of_loading (%s)",
    async (path) => {
      const gateway = served();
      const view = renderApp({ path: "/library", gateway });
      await screen.findByRole("heading", { level: 1 });
      act(() => {
        setOnline(false);
      });
      await act(() => view.router.navigate(path));
      expect(await screen.findByText(gt("offlineEmpty"))).toBeVisible();
      expect(screen.getByRole("link", { name: gt("toHome") })).toBeVisible();
      expect(screen.queryByText(gt("loading"))).not.toBeInTheDocument();
      act(() => {
        setOnline(true);
      });
      await stepHeading("keywords");
    },
  );

  test("f03_r01_finishing_keeps_the_focus_on_the_page", async () => {
    const user = userEvent.setup();
    const gateway = served({ step: "wrap_up", result: { correct: 8, total: 10 } });
    renderApp({ path: PATH, gateway });
    await stepHeading("wrap_up");
    await user.click(button(gt("wrap.finish")));
    const done = await screen.findByRole("heading", { name: gt("finished.title") });
    await waitFor(() => {
      expect(document.activeElement).toBe(done);
    });
  });

  test("f07_r11_adding_a_word_by_hand_keeps_the_focus", async () => {
    const user = userEvent.setup();
    const gateway = served();
    renderApp({ path: PATH, gateway });
    await stepHeading("keywords");
    await user.click(button(gt("keywords.add", { word: "deposit" })));
    const added = await screen.findByText(gt("keywords.added"));
    await waitFor(() => {
      expect(document.activeElement).toBe(added);
    });
  });

  test("f07_r11_switching_automatic_adding_off_stops_it", async () => {
    const user = userEvent.setup();
    const gateway = served();
    gateway.delayNext("POST /api/v1/cards", 40);
    renderApp({ path: PATH, gateway });
    await stepHeading("keywords");
    const auto = screen.getByRole("checkbox", { name: gt("keywords.auto") });
    await user.click(auto);
    await user.click(auto);
    await screen.findByText(gt("keywords.added"));
    expect(cards(gateway)).toHaveLength(1);
  });

  test("f03_r01_the_questions_start_without_browser_storage", async () => {
    const user = userEvent.setup();
    const gateway = withTest(served({ step: "listen" }));
    const view = renderApp({ path: PATH, gateway });
    await stepHeading("listen");
    const refuse = () => {
      throw new DOMException("refused", "SecurityError");
    };
    vi.stubGlobal("sessionStorage", { getItem: refuse, setItem: refuse, removeItem: refuse });
    await user.click(button(gt("listen.start")));
    await waitFor(() => {
      expect(view.router.state.location.pathname).toMatch(/^\/practice\//);
    });
  });
});
