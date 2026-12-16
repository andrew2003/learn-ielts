import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test } from "vitest";

import "../../../test/idb";
import { violationsIn } from "../../../test/a11y";
import { FakeGateway } from "../../../test/fake-gateway";
import { fillQuestions } from "../../../test/fake-practice";
import { openRoom } from "../../../test/room-harness";
import { renderApp } from "../../../test/render-app";
import { setViewport } from "../../../test/viewport";
import { i18n } from "../../../i18n/setup";

const en = i18n.getFixedT("en", "listening");
const lib = i18n.getFixedT("en", "library");

const SECTION_A = "0192f2a0-0000-7000-8000-0000000000a1";
const SECTION_B = "0192f2a0-0000-7000-8000-0000000000a2";

const group = (
  position: number,
  part: number,
  type: string | null,
  source: "user" | "ai" | "import" = "user",
) => ({
  position,
  part,
  first_question: position * 5 - 4,
  last_question: position * 5,
  question_type: type === null ? null : { value: type, source },
});

function setup() {
  const gateway = new FakeGateway({ signedIn: true });
  const sections = (id: string, groups: ReturnType<typeof group>[]) =>
    [{ id, skill: "listening", complete: true, exam_allowed: true, reasons: [], groups }] as never;
  gateway.content.addTest(
    gateway.me.id,
    { title: "Cambridge 1", source: "official", topic: { value: "education", source: "user" } },
    {
      sections: sections(SECTION_A, [
        group(1, 1, "form_completion"),
        group(2, 1, "multiple_choice"),
        group(3, 2, "form_completion", "ai"),
        group(4, 2, null),
      ]),
    },
  );
  gateway.content.addTest(
    gateway.me.id,
    { title: "Cambridge 2", source: "user_upload", topic: { value: "transport", source: "ai" } },
    { sections: sections(SECTION_B, [group(1, 3, "matching")]) },
  );
  return gateway;
}

const open = (path = "/listening/practice", gateway = setup()) =>
  renderApp({ gateway, path, language: "en" });

const lastQuery = (gateway: FakeGateway) => gateway.content.listTestQueries.at(-1) ?? "";
const sectionCard = (title: string) =>
  screen.getByRole("heading", { name: title }).closest("li") as HTMLElement;

beforeEach(() => {
  localStorage.clear();
  setViewport(1280);
});
afterEach(() => {
  cleanup();
});

describe("filters", () => {
  test("f03_r12_practice_tab_sends_the_filters_and_keeps_them_in_the_url", async () => {
    const user = userEvent.setup();
    const gateway = setup();
    const view = open("/listening/practice", gateway);
    await screen.findByRole("heading", { name: "Cambridge 1" });
    expect(lastQuery(gateway)).not.toMatch(/question_type|topic|source|done/);
    await user.selectOptions(screen.getByLabelText(en("practice.filterType")), "form_completion");
    await user.selectOptions(screen.getByLabelText(en("practice.filterTopic")), "education");
    await user.selectOptions(screen.getByLabelText(en("practice.filterSource")), "official");
    await user.selectOptions(screen.getByLabelText(en("practice.filterDone")), "todo");
    await waitFor(() => {
      expect(lastQuery(gateway)).toBe(
        "?skill=listening&question_type=form_completion&topic=education&source=official&done=false",
      );
    });
    expect(view.router.state.location.search).toBe(
      "?type=form_completion&topic=education&source=official&done=todo",
    );
    cleanup();
    open(
      "/listening/practice?type=form_completion&topic=education&source=official&done=todo",
      gateway,
    );
    expect(await screen.findByLabelText(en("practice.filterType"))).toHaveValue("form_completion");
    expect(screen.getByLabelText(en("practice.filterDone"))).toHaveValue("todo");
    cleanup();
    const clean = open("/listening/practice?type=form_completion", gateway);
    await user.selectOptions(await screen.findByLabelText(en("practice.filterType")), "");
    await waitFor(() => {
      expect(clean.router.state.location.search).toBe("");
    });
    expect(lastQuery(gateway)).toBe("?skill=listening");
  });

  test("f03_r12_part_and_type_filter_the_groups_and_hide_empty_sections", async () => {
    const user = userEvent.setup();
    open();
    await screen.findByRole("heading", { name: "Cambridge 1" });
    expect(screen.getAllByRole("checkbox")).toHaveLength(5);
    await user.selectOptions(screen.getByLabelText(en("practice.filterPart")), "2");
    await waitFor(() => {
      expect(screen.queryByRole("heading", { name: "Cambridge 2" })).not.toBeInTheDocument();
    });
    expect(screen.getAllByRole("checkbox")).toHaveLength(2);
    expect(screen.getByText(en("practice.aiLabelled"))).toBeVisible();
    expect(
      screen.getByRole("checkbox", {
        name: en("practice.group", {
          first: 11,
          last: 15,
          type: en("practice.type.form_completion"),
        }),
      }),
    ).toBeVisible();
    expect(
      screen.getByRole("checkbox", {
        name: en("practice.group", { first: 16, last: 20, type: en("practice.noType") }),
      }),
    ).toBeVisible();
  });

  test("f03_r12_practice_tab_states", async () => {
    const user = userEvent.setup();
    const gateway = setup();
    const view = open("/listening/practice?type=map_labelling", gateway);
    expect(await screen.findByText(en("practice.noMatch"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: en("practice.clear") }));
    await screen.findByRole("heading", { name: "Cambridge 1" });
    expect(view.router.state.location.search).toBe("");
    cleanup();

    const empty = new FakeGateway({ signedIn: true });
    open("/listening/practice", empty);
    expect(await screen.findByText(en("page.empty"))).toBeVisible();
    cleanup();

    const broken = setup();
    broken.script("GET /api/v1/tests", { status: 500, code: "INTERNAL" });
    open("/listening/practice", broken);
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { name: "Cambridge 1" })).toBeVisible();
    cleanup();

    setViewport(360);
    const small = open();
    await screen.findByRole("heading", { name: "Cambridge 1" });
    expect(await violationsIn(small.container)).toEqual([]);
    cleanup();
    const viGateway = setup();
    viGateway.me = { ...viGateway.me, locale: "vi" };
    const dark = renderApp({
      gateway: viGateway,
      path: "/listening/practice",
      language: "vi",
      theme: "dark",
    });
    await screen.findByRole("heading", { name: "Cambridge 1" });
    expect(
      screen.getByLabelText(i18n.getFixedT("vi", "listening")("practice.filterType")),
    ).toBeVisible();
    expect(await violationsIn(dark.container)).toEqual([]);
  });

  test("f03_r12_filter_bar_is_in_tab_order_before_the_sections", async () => {
    const user = userEvent.setup();
    open();
    await screen.findByRole("heading", { name: "Cambridge 1" });
    screen.getByRole("tab", { name: en("page.tab.practice") }).focus();
    const order: string[] = [];
    for (let step = 0; step < 6; step += 1) {
      await user.tab();
      order.push((document.activeElement as HTMLElement).tagName);
    }
    expect(order.slice(0, 5)).toEqual(["SELECT", "SELECT", "SELECT", "SELECT", "SELECT"]);
  });
});

describe("practising groups", () => {
  const tick = (first: number, last: number, type: string) =>
    screen.getByRole("checkbox", { name: en("practice.group", { first, last, type }) });

  test("f02_r04_chosen_groups_start_one_practice_attempt", async () => {
    const user = userEvent.setup();
    const gateway = setup();
    const view = open("/listening/practice", gateway);
    await screen.findByRole("heading", { name: "Cambridge 1" });
    const card = sectionCard("Cambridge 1");
    const start = within(card).getByRole("button", { name: en("practice.start", { count: 0 }) });
    expect(start).toBeDisabled();
    await user.click(tick(6, 10, en("practice.type.multiple_choice")));
    await user.click(tick(16, 20, en("practice.noType")));
    await user.click(
      within(card).getByRole("button", { name: en("practice.start", { count: 2 }) }),
    );
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("radio", { name: "20 minutes" }));
    await user.click(within(dialog).getByRole("radio", { name: "Only at the end" }));
    gateway.script("POST /api/v1/attempts", "network");
    await user.click(within(dialog).getByRole("button", { name: lib("practiceStart.confirm") }));
    expect(await screen.findByRole("alert")).toHaveTextContent(lib("start.problem.retry"));
    expect(gateway.count("POST /api/v1/attempts")).toBe(1);
    await user.click(
      within(card).getByRole("button", { name: en("practice.start", { count: 2 }) }),
    );
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: lib("practiceStart.confirm"),
      }),
    );
    await waitFor(() => {
      expect(view.router.state.location.pathname).toMatch(/^\/practice\//);
    });
    expect(gateway.practice.createBodies).toHaveLength(1);
    expect(gateway.practice.createBodies[0]).toMatchObject({
      mode: "practice",
      target: { type: "question_groups", id: SECTION_A, positions: [2, 4] },
      options: { reveal: "at_end" },
    });
    const keys = gateway.calls
      .filter((call) => call.method === "POST" && call.path === "/api/v1/attempts")
      .map((call) => call.key);
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBe(keys[1]);
    expect(
      gateway.practice.attempt(view.router.state.location.pathname.replace("/practice/", ""))
        .practice?.selection,
    ).toEqual([2, 4]);
  });

  test("f02_r04_a_call_never_mixes_groups_of_two_sections", async () => {
    const user = userEvent.setup();
    const gateway = setup();
    open("/listening/practice", gateway);
    await screen.findByRole("heading", { name: "Cambridge 2" });
    await user.click(tick(1, 5, en("practice.type.form_completion")));
    await user.click(tick(1, 5, en("practice.type.matching")));
    await user.click(
      within(sectionCard("Cambridge 2")).getByRole("button", {
        name: en("practice.start", { count: 1 }),
      }),
    );
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: lib("practiceStart.confirm"),
      }),
    );
    await waitFor(() => {
      expect(gateway.practice.createBodies).toHaveLength(1);
    });
    expect(gateway.practice.createBodies[0]).toMatchObject({
      target: { type: "question_groups", id: SECTION_B, positions: [1] },
    });
  });

  test("f02_r04_the_whole_section_button_stays", async () => {
    open();
    await screen.findByRole("heading", { name: "Cambridge 1" });
    expect(
      within(sectionCard("Cambridge 1")).getByRole("button", { name: lib("sections.practice") }),
    ).toBeVisible();
  });
});

describe("the room", () => {
  test("f02_r04_the_room_opens_an_attempt_with_a_selection", async () => {
    const questions = fillQuestions(40)
      .filter((question) => question.number >= 6 && question.number <= 10)
      .map((question) => ({ ...question, part: 1 }));
    openRoom({ questions, practice: { selection: [2] } });
    await screen.findByRole("heading", { name: "Part 1" });
    for (const number of [6, 7, 8, 9, 10]) {
      expect(
        screen.getByRole("textbox", { name: new RegExp(`^Question ${String(number)}\\b`) }),
      ).toBeVisible();
    }
    expect(screen.queryByRole("textbox", { name: /^Question 1\b/ })).toBeNull();
    expect(screen.getByRole("toolbar", { name: "Listening tools" })).toBeVisible();
  });
});
