import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import { violationsIn } from "../../../test/a11y";
import type { FakeGateway } from "../../../test/fake-gateway";
import { makeExercise, makeTopic } from "../../../test/fake-grammar";
import type { ExerciseSpec } from "../../../test/fake-grammar";
import { setViewport } from "../../../test/viewport";
import { gr, open, signedIn } from "../harness";

const FIX = "/grammar/play/fix-error/GR-2-04";
const BUILD = "/grammar/play/build-sentence/GR-2-04";

function gameGateway(count = 8): FakeGateway {
  const gateway = signedIn();
  const fix: ExerciseSpec[] = Array.from({ length: count }, (_, index) =>
    makeExercise(index + 1, "fix_error"),
  );
  const reorder: ExerciseSpec[] = Array.from({ length: count }, (_, index) =>
    makeExercise(index + 101, "reorder"),
  );
  gateway.grammar.gameSpecs = { game_fix_error: fix, game_reorder: reorder };
  return gateway;
}

async function fixRight(user: ReturnType<typeof userEvent.setup>) {
  const field = await screen.findByRole("textbox", { name: gr("exercise.fixLabel") });
  await user.clear(field);
  await user.type(field, "She goes to school.");
  await user.click(screen.getByRole("button", { name: gr("exercise.check") }));
}

async function buildRight(user: ReturnType<typeof userEvent.setup>) {
  for (const piece of ["She", "goes", "to", "school"]) {
    await user.click(await screen.findByRole("button", { name: piece, pressed: false }));
  }
  await user.click(screen.getByRole("button", { name: gr("exercise.check") }));
}

describe("grammar games", () => {
  test("f08_r09_both_games_play_a_round_in_the_shared_frame", async () => {
    const user = userEvent.setup();
    const gateway = gameGateway();
    open(FIX, gateway);
    await screen.findByText(gr("game.progress", { current: 1, total: 8 }));
    expect(document.body.innerHTML).not.toContain("She goes to school.");
    await fixRight(user);
    expect(await screen.findByText(/Answer: She goes to school\./)).toBeVisible();
    for (let at = 1; at < 8; at += 1) {
      await user.click(screen.getByRole("button", { name: gr("lesson.next") }));
      await screen.findByText(gr("game.progress", { current: at + 1, total: 8 }));
      await fixRight(user);
    }
    await user.click(await screen.findByRole("button", { name: gr("game.result") }));
    expect(await screen.findByText(gr("game.score", { right: 8, total: 8 }))).toBeVisible();
    expect(screen.getByRole("link", { name: gr("game.backToTopics") })).toHaveAttribute(
      "href",
      "/grammar/topics",
    );
    expect(screen.getByRole("link", { name: gr("game.other.buildSentence") })).toHaveAttribute(
      "href",
      BUILD,
    );
    await user.click(screen.getByRole("button", { name: gr("game.again") }));
    await screen.findByText(gr("game.progress", { current: 1, total: 8 }));
    expect(gateway.grammar.started).toHaveLength(2);
    expect(gateway.grammar.sessions).toHaveLength(2);
    expect(document.body.textContent).not.toMatch(/points|streak/i);
  });

  test("f08_r09_build_the_sentence_plays_a_round_too", async () => {
    const user = userEvent.setup();
    const gateway = gameGateway(4);
    open(BUILD, gateway);
    await screen.findByText(gr("game.progress", { current: 1, total: 4 }));
    for (let at = 0; at < 4; at += 1) {
      await buildRight(user);
      await screen.findByText(/Answer:/);
      await user.click(
        screen.getByRole("button", { name: at === 3 ? gr("game.result") : gr("lesson.next") }),
      );
    }
    await screen.findByText(gr("game.score", { right: 4, total: 4 }));
    expect(gateway.grammar.started[0]).toEqual({ topic_code: "GR-2-04", mode: "game_reorder" });
  });

  test("f08_r09_leaving_a_game_resumes_at_the_first_unanswered_exercise", async () => {
    const gateway = gameGateway();
    const specs = gateway.grammar.gameSpecs.game_fix_error ?? [];
    gateway.grammar.startAnswers = specs.slice(0, 3).map((spec, index) => ({
      answer_id: `0192e1b4-2a6d-7c80-8f44-6b7a9d10${String(index + 1).padStart(4, "0")}`,
      exercise_id: spec.exercise.exercise_id,
      value: "She goes to school.",
      correct: true,
      accepted: spec.accepted,
      explanation: spec.explanation,
      error_code: null,
      feedback: null,
      disputed: false,
    }));
    open(FIX, gateway);
    expect(await screen.findByText(gr("game.progress", { current: 4, total: 8 }))).toBeVisible();
  });

  test("f08_r09_a_game_never_calls_the_step_update_and_finishes_once", async () => {
    const user = userEvent.setup();
    const gateway = gameGateway(4);
    open(FIX, gateway);
    for (let at = 0; at < 4; at += 1) {
      await fixRight(user);
      await screen.findByText(/Answer:/);
      await user.click(
        screen.getByRole("button", { name: at === 3 ? gr("game.result") : gr("lesson.next") }),
      );
    }
    await screen.findByText(gr("game.score", { right: 4, total: 4 }));
    expect(gateway.grammar.patches).toEqual([{ finished: true }]);
  });

  test("f08_r09_a_409_session_finished_is_not_an_error", async () => {
    const user = userEvent.setup();
    const gateway = gameGateway(4);
    open(FIX, gateway);
    for (let at = 0; at < 3; at += 1) {
      await fixRight(user);
      await user.click(await screen.findByRole("button", { name: gr("lesson.next") }));
    }
    await fixRight(user);
    await screen.findByText(/Answer:/);
    gateway.grammar.finishOnRead = true;
    const held = gateway.grammar.sessions[0];
    if (held !== undefined) {
      held.finished = true;
    }
    await user.click(screen.getByRole("button", { name: gr("game.result") }));
    await screen.findByText(gr("game.end"));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  test("f08_r09_not_enough_exercises_is_an_empty_state", async () => {
    const few = gameGateway(3);
    open(FIX, few);
    expect(await screen.findByText(gr("game.notEnough"))).toBeVisible();
    expect(screen.getByRole("link", { name: gr("game.toLesson") })).toHaveAttribute(
      "href",
      "/grammar/lesson/GR-2-04",
    );

    const other = gameGateway();
    other.grammar.gameStartCode = "NOT_FOUND";
    open(BUILD, other);
    expect(await screen.findByText(gr("lesson.preparing"))).toBeVisible();
  });

  test("f08_r09_an_unknown_game_or_code_shows_the_not_found_page", async () => {
    open("/grammar/play/whatever/GR-2-04", gameGateway());
    expect(await screen.findByRole("heading", { name: "Page not found" })).toBeVisible();
    open("/grammar/play/fix-error/xyz", gameGateway());
    await waitFor(() => {
      expect(screen.getAllByRole("heading", { name: "Page not found" }).length).toBe(2);
    });
  });

  test("f08_r09_topic_rows_and_the_wrap_up_link_to_both_games", async () => {
    const gateway = gameGateway();
    gateway.grammar.topics = [makeTopic("GR-2-04"), makeTopic("GR-2-05", { available: false })];
    open("/grammar/topics", gateway);
    const fix = await screen.findByRole("link", { name: /Fix the error: Topic GR-2-04/ });
    expect(fix).toHaveAttribute("href", FIX);
    expect(screen.getByRole("link", { name: /Build the sentence: Topic GR-2-04/ })).toHaveAttribute(
      "href",
      BUILD,
    );
    expect(screen.queryByRole("link", { name: /Fix the error: Topic GR-2-05/ })).toBeNull();
  });

  test("f08_r09_a_game_round_is_accessible_on_a_phone_in_both_languages", async () => {
    setViewport(360);
    for (const language of ["en", "vi"] as const) {
      for (const path of [FIX, BUILD]) {
        const view = open(path, gameGateway(), language);
        await waitFor(() => {
          expect(document.querySelector(".grammar-exercise")).not.toBeNull();
        });
        expect(await violationsIn(view.container)).toEqual([]);
        const main = document.querySelector("main") as HTMLElement;
        expect(main.scrollWidth).toBeLessThanOrEqual(main.clientWidth);
        view.unmount();
      }
    }
  });
});
