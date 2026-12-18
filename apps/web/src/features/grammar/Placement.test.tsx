import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { makeExercise } from "../../test/fake-grammar";
import { setViewport } from "../../test/viewport";
import { gr, open, signedIn } from "./harness";

function placementGateway(count = 5) {
  const gateway = signedIn();
  gateway.grammar.placement.specs = Array.from({ length: count }, (_, index) =>
    makeExercise(index + 1, index % 2 === 0 ? "choose_answer" : "fill_blank"),
  );
  return gateway;
}

describe("placement", () => {
  test("f08_r05_the_grammar_check_can_be_skipped_at_every_point", async () => {
    const user = userEvent.setup();
    const skipOne = () => screen.getByRole("button", { name: gr("placement.skipQuestion") });

    const answerTwo = placementGateway();
    open("/grammar/placement", answerTwo);
    await screen.findByText(gr("practice.counter", { current: 1, total: 5 }));
    await user.click(await screen.findByRole("radio", { name: "an" }));
    await user.click(screen.getByRole("button", { name: gr("exercise.check") }));
    await user.click(skipOne());
    await user.click(await screen.findByRole("radio", { name: "an" }));
    await user.click(screen.getByRole("button", { name: gr("exercise.check") }));
    await user.click(skipOne());
    await user.click(skipOne());
    await screen.findByText(gr("placement.result", { level: 2 }));
    expect(answerTwo.grammar.placed).toHaveLength(1);
    expect(answerTwo.grammar.placed[0]?.["answers"]).toHaveLength(2);
    expect(screen.getByText(gr("placement.everyTopicOpen"))).toBeVisible();
  });

  test("f08_r05_skipping_the_whole_check_or_every_question_sends_skip", async () => {
    const user = userEvent.setup();
    const whole = placementGateway();
    open("/grammar/placement", whole);
    await user.click(await screen.findByRole("button", { name: gr("placement.skipAll") }));
    await screen.findByText(gr("placement.skippedResult"));
    expect(whole.grammar.placed).toEqual([{ skip: true }]);

    const every = placementGateway(2);
    open("/grammar/placement", every);
    for (let at = 0; at < 2; at += 1) {
      await user.click(await screen.findByRole("button", { name: gr("placement.skipQuestion") }));
    }
    await waitFor(() => {
      expect(every.grammar.placed).toEqual([{ skip: true }]);
    });
  });

  test("f08_r05_a_finished_check_shows_the_result_and_a_missing_one_says_so", async () => {
    const user = userEvent.setup();
    const done = placementGateway();
    done.grammar.placement.state = "done";
    done.grammar.placement.level = 3;
    open("/grammar/placement", done);
    await screen.findByText(gr("placement.result", { level: 3 }));
    expect(screen.queryByRole("radio", { name: "an" })).not.toBeInTheDocument();

    const missing = placementGateway();
    missing.grammar.placementStatus = 404;
    open("/grammar/placement", missing);
    expect(await screen.findByText(gr("placement.unavailable"))).toBeVisible();
    expect(screen.getByRole("link", { name: gr("placement.later") })).toBeVisible();
    await user.tab();
  });

  test("f08_r05_placement_questions_carry_no_answer_key_in_the_dom", async () => {
    const gateway = placementGateway();
    const view = open("/grammar/placement", gateway);
    await screen.findByText(gr("practice.counter", { current: 1, total: 5 }));
    const wire = JSON.stringify(gateway.grammar.placement.specs.map((spec) => spec.exercise));
    for (const word of ["accepted", "explanation", "correct"]) {
      expect(wire).not.toContain(word);
      expect(view.container.innerHTML).not.toContain(`"${word}"`);
    }
    expect(screen.queryByText(/Because/)).not.toBeInTheDocument();
  });

  test("f08_r05_the_check_is_accessible_on_a_phone_in_both_languages", async () => {
    setViewport(360);
    for (const language of ["en", "vi"] as const) {
      const view = open("/grammar/placement", placementGateway(), language);
      await screen.findByRole("button", { name: gr("placement.skipAll") }).catch(() => undefined);
      await screen.findByRole("heading", { level: 1 });
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(await violationsIn(view.container)).toEqual([]);
      view.unmount();
    }
  });
});
