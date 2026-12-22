import "../../test/idb";
import { screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { i18n } from "../../i18n/setup";
import { makeDailyItem, makeDailySession } from "../../test/fake-daily";
import { DEFAULT_ME, FakeGateway } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";
import { CODE, gr, lessonGateway, open } from "../grammar/harness";
import { writeRun } from "./run-store";

const ht = (key: string) => i18n.getFixedT("en", "home")(key);
const endTitle = () => i18n.getFixedT("en", "vocab")("end.title");

function wrapUp(topic: string): FakeGateway {
  const gateway = lessonGateway();
  gateway.grammar.startStep = "wrap_up";
  gateway.daily.session = makeDailySession([
    makeDailyItem(1, {
      kind: "grammar_lesson",
      state: "in_progress",
      target: { topic_code: topic, section_id: null, pattern_id: null },
    }),
  ]);
  return gateway;
}

function vocabulary(): FakeGateway {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.daily.session = makeDailySession([makeDailyItem(1, { state: "in_progress" })]);
  return gateway;
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});

describe("automatic done", () => {
  test("f10_r07_end_screen_marks_only_matching_item", async () => {
    writeRun(DEFAULT_ME.id, "2026-12-22");
    const other = wrapUp("GR-9-99");
    const view = open(`/grammar/lesson/${CODE}`, other);
    await screen.findByRole("link", { name: gr("wrap.back") });
    await waitFor(() => {
      expect(other.count("GET /api/v1/daily-session")).toBeGreaterThan(0);
    });
    expect(other.daily.progress).toHaveLength(0);
    view.unmount();

    const matching = wrapUp(CODE);
    open(`/grammar/lesson/${CODE}`, matching);
    await waitFor(() => {
      expect(matching.daily.progress.map((entry) => entry.state)).toEqual(["done"]);
    });
    expect(await screen.findByText(ht("bar.finished"))).toBeVisible();
    expect(matching.daily.progress).toHaveLength(1);
  });

  test("f10_r07_vocabulary_end_screen_marks_the_review", async () => {
    writeRun(DEFAULT_ME.id, "2026-12-22");
    const gateway = vocabulary();
    renderApp({ path: "/vocabulary/review", gateway });
    await screen.findByRole("heading", { name: endTitle() });
    await waitFor(() => {
      expect(gateway.daily.progress.map((entry) => entry.state)).toEqual(["done"]);
    });
  });

  test("f10_r07_end_screen_without_a_run_posts_nothing", async () => {
    const gateway = vocabulary();
    renderApp({ path: "/vocabulary/review", gateway });
    await screen.findByRole("heading", { name: endTitle() });
    expect(gateway.daily.progress).toHaveLength(0);
    expect(gateway.count("GET /api/v1/daily-session")).toBe(0);
  });
});
