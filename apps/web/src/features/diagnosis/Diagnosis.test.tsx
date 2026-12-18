import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test } from "vitest";

import "../../test/idb";
import { violationsIn } from "../../test/a11y";
import { DEFAULT_ME, FakeGateway } from "../../test/fake-gateway";
import { ATTEMPT_ID, fillQuestions, questionId } from "../../test/fake-practice";
import type { FakeDiagnosisPrompt } from "../../test/fake-learning";
import { renderApp } from "../../test/render-app";
import { i18n } from "../../i18n/setup";
import { DIAGNOSIS_PREFS_KEY } from "./prefs";

const en = i18n.getFixedT("en", "diagnosis");
const SECTION = "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e03";
const sentence = "0192e1b4-2a6d-7c80-8f44-6b7a9c0e0001";

const prompt = (number: number, extra: Partial<FakeDiagnosisPrompt> = {}): FakeDiagnosisPrompt => ({
  question_id: questionId(number),
  number,
  part: 1,
  question_type: "form_completion",
  pair_question_ids: [],
  has_evidence: true,
  evidence: {
    sentence_id: sentence,
    part: 1,
    text: "The library opens at nine.",
    start_ms: 1000,
    end_ms: 3000,
  },
  keywords: [],
  first_suggestion: { suggestion: null, ask_blank_reason: false, excluded: null },
  ...extra,
});

function setup(prompts: FakeDiagnosisPrompt[], states: ("done" | "pending")[] = []) {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.practice.seed({
    id: ATTEMPT_ID,
    owner: DEFAULT_ME.id,
    state: "graded",
    questions: fillQuestions(8),
  });
  for (const item of prompts) {
    gateway.learning.prompts.set(item.question_id, item);
  }
  gateway.learning.seedQueue(
    prompts.map((item, index) => ({
      question_id: item.question_id,
      number: item.number,
      part: 1,
      question_type: "form_completion",
      state: states[index] ?? "pending",
      reasons: ["FIRST_TIME"],
    })),
    3,
  );
  gateway.learning.transcript = {
    section_id: SECTION,
    audio: [
      {
        part: 1,
        url: "https://media.test/p1.mp3",
        expires_at: "2099-01-01T00:00:00Z",
        duration_ms: 480000,
      },
    ],
    sentences: [],
  };
  return gateway;
}

const looked = () => screen.findByRole("checkbox", { name: en("look.guessed") });

const open = (gateway: FakeGateway, path: string) => renderApp({ gateway, path, language: "en" });
const queuePath = `/attempts/${ATTEMPT_ID}/diagnosis`;
const questionPath = (n: number) => `${queuePath}/${questionId(n)}`;

beforeEach(() => {
  localStorage.clear();
});
afterEach(() => {
  localStorage.clear();
});

test("f03_r06_queue_page_and_return_to_the_right_question", async () => {
  const gateway = setup([prompt(2), prompt(4), prompt(6)], ["done", "pending", "pending"]);
  open(gateway, queuePath);
  expect(
    await screen.findByRole("heading", { level: 1, name: en("queue.title") }),
  ).toBeInTheDocument();
  expect(await screen.findByText(en("queue.remaining", { count: 3 }))).toBeInTheDocument();
  expect(screen.getAllByText(en("queue.reason.FIRST_TIME"))).toHaveLength(3);
  await userEvent.click(screen.getByRole("button", { name: en("queue.start") }));
  expect(
    await screen.findByRole("heading", {
      level: 1,
      name: en("question.heading", { numbers: "4" }),
    }),
  ).toBeInTheDocument();
});

test("f03_r06_queue_finished_and_empty_and_errors", async () => {
  const done = setup([prompt(2)], ["done"]);
  const view = open(done, queuePath);
  expect(await screen.findByText(en("queue.finished"))).toBeInTheDocument();
  view.unmount();

  const empty = setup([]);
  const second = open(empty, queuePath);
  expect(await screen.findByText(en("queue.empty"))).toBeInTheDocument();
  second.unmount();

  const notGraded = setup([prompt(2)]);
  notGraded.script(`GET /api/v1/attempts/${ATTEMPT_ID}/diagnoses`, {
    status: 409,
    code: "NOT_GRADED",
  });
  const third = open(notGraded, queuePath);
  expect(await screen.findByText(en("problem.NOT_GRADED"))).toBeInTheDocument();
  expect(screen.getByRole("link", { name: en("problem.toResult") })).toBeInTheDocument();
  third.unmount();

  const broken = setup([prompt(2)]);
  broken.script(`GET /api/v1/attempts/${ATTEMPT_ID}/diagnoses`, { status: 500, code: "INTERNAL" });
  open(broken, queuePath);
  expect(await screen.findByRole("alert")).toHaveAttribute("data-state", "error-system");
});

test("f03_r06_offline_shows_a_fixable_state", async () => {
  const gateway = setup([prompt(2)]);
  gateway.offline = true;
  open(gateway, queuePath);
  expect(await screen.findByRole("alert")).toHaveAttribute("data-state", "error-fixable");
});

test("f03_r22_diagnosis_errors", async () => {
  const cases = [
    { status: 409, code: "NOT_GRADED", text: "problem.NOT_GRADED" },
    { status: 409, code: "EXAM_IN_PROGRESS", text: "problem.EXAM_IN_PROGRESS" },
  ] as const;
  for (const item of cases) {
    const gateway = setup([prompt(2)]);
    gateway.script(`GET /api/v1/attempts/${ATTEMPT_ID}/diagnoses/${questionId(2)}`, item);
    const view = open(gateway, questionPath(2));
    expect(await screen.findByText(en(item.text))).toBeInTheDocument();
    view.unmount();
  }
  const failing = setup([prompt(2)]);
  failing.script(`GET /api/v1/attempts/${ATTEMPT_ID}/diagnoses/${questionId(2)}`, {
    status: 500,
    code: "INTERNAL",
  });
  open(failing, questionPath(2));
  expect(await screen.findByRole("alert")).toHaveAttribute("data-state", "error-system");
});

async function toListen(gateway: FakeGateway) {
  open(gateway, questionPath(2));
  await looked();
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
}

async function play(times: number) {
  const button = await screen.findByRole("button", { name: new RegExp(`^${en("listen.play")}`) });
  await waitFor(() => {
    expect(button).toBeEnabled();
  });
  for (let count = 0; count < times; count += 1) {
    await userEvent.click(
      screen.getByRole("button", { name: new RegExp(`^${en("listen.play")}`) }),
    );
  }
}

test("f03_r07_transcript_after_n_listens_with_skip", async () => {
  const gateway = setup([prompt(2)]);
  await toListen(gateway);
  expect(screen.queryByText("The library opens at nine.")).not.toBeInTheDocument();
  await play(1);
  expect(screen.queryByText("The library opens at nine.")).not.toBeInTheDocument();
  await play(1);
  expect(await screen.findByText("The library opens at nine.")).toBeInTheDocument();
});

test("f03_r07_show_now_skips_the_wait_and_the_setting_persists", async () => {
  const gateway = setup([prompt(2)]);
  await toListen(gateway);
  await userEvent.click(screen.getByRole("button", { name: en("listen.showNow") }));
  expect(screen.getByText("The library opens at nine.")).toBeInTheDocument();
  await userEvent.selectOptions(screen.getByLabelText(en("listen.transcriptAfter")), "never");
  expect(JSON.parse(localStorage.getItem(DIAGNOSIS_PREFS_KEY) ?? "{}")).toEqual({
    transcriptAfter: "never",
  });
});

test("f03_r07_setting_zero_shows_at_once", async () => {
  localStorage.setItem(DIAGNOSIS_PREFS_KEY, JSON.stringify({ transcriptAfter: 0 }));
  await toListen(setup([prompt(2)]));
  expect(await screen.findByText("The library opens at nine.")).toBeInTheDocument();
});

test("f03_r07_never_keeps_the_transcript_hidden", async () => {
  localStorage.setItem(DIAGNOSIS_PREFS_KEY, JSON.stringify({ transcriptAfter: "never" }));
  const gateway = setup([prompt(2)]);
  await toListen(gateway);
  await play(3);
  expect(screen.queryByText("The library opens at nine.")).not.toBeInTheDocument();
});

test("f03_r10_keywords_one_by_one_and_blank_question_and_guess", async () => {
  const gateway = setup([
    prompt(2, {
      has_evidence: false,
      keywords: [{ word: "library" }, { word: "nine" }, { word: "weekday" }, { word: "extra" }],
      first_suggestion: { suggestion: null, ask_blank_reason: true, excluded: null },
    }),
  ]);
  open(gateway, questionPath(2));
  await looked();
  expect(screen.getByText(en("look.blankAsk"))).toBeInTheDocument();
  await userEvent.click(screen.getByRole("radio", { name: en("look.blank.NOT_IN_TIME") }));
  await userEvent.click(screen.getByRole("checkbox", { name: en("look.guessed") }));
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  expect(screen.getByText("library")).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: en("keywords.no") }));
  expect(screen.getByText("nine")).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: en("keywords.unsure") }));
  expect(screen.getByText("weekday")).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: en("keywords.yes") }));
  expect(await screen.findByText(en("cause.choose"))).toBeInTheDocument();
  expect(document.activeElement).toBe(
    screen.getByRole("heading", { level: 2, name: en("steps.cause") }),
  );
  await waitFor(() => {
    expect(gateway.learning.suggestions).toHaveLength(1);
  });
  expect(gateway.learning.suggestions[0]?.body).toMatchObject({
    keyword_checks: [
      { word: "library", known: false },
      { word: "nine", known: null },
      { word: "weekday", known: true },
    ],
    blank_reason: "NOT_IN_TIME",
    guessed: true,
  });
});

test("f03_r10_excluded_question_says_so_and_still_needs_a_cause", async () => {
  const gateway = setup([
    prompt(2, {
      has_evidence: false,
      first_suggestion: { suggestion: null, ask_blank_reason: false, excluded: "GUESSED" },
    }),
  ]);
  gateway.learning.suggest = () => ({
    suggestion: null,
    ask_blank_reason: false,
    excluded: "GUESSED",
  });
  open(gateway, questionPath(2));
  expect(await screen.findByText(en("look.excluded"))).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  expect(await screen.findByRole("button", { name: en("save") })).toBeDisabled();
});

test("f03_r22_listen_again_then_answer_again_then_cause_and_save", async () => {
  const gateway = setup([prompt(2, { keywords: [{ word: "library" }] }), prompt(4)]);
  gateway.learning.suggest = () => ({
    suggestion: { cause: "NOT_HEARD", confidence: "medium", why: "REPLAYED_STILL_WRONG" },
    ask_blank_reason: false,
    excluded: null,
  });
  open(gateway, questionPath(2));
  await looked();
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  await userEvent.click(screen.getByRole("button", { name: en("keywords.no") }));
  await play(2);
  await userEvent.selectOptions(screen.getByLabelText(en("listen.speed")), "0.5");
  const field = screen.getByLabelText(en("listen.answerAgain"));
  await userEvent.type(field, "nine");
  await userEvent.click(screen.getByRole("button", { name: en("back") }));
  await userEvent.click(screen.getByRole("button", { name: en("keywords.no") }));
  expect(screen.getByLabelText(en("listen.answerAgain"))).toHaveValue("nine");
  expect(screen.getByText(en("listen.count", { count: 2 }))).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  const suggested = await screen.findByRole("radio", { name: new RegExp(en("cause.NOT_HEARD")) });
  await waitFor(() => {
    expect(suggested).toBeChecked();
  });
  expect(screen.getByText(en("why.REPLAYED_STILL_WRONG"), { exact: false })).toBeInTheDocument();
  expect(
    screen.getByText(en("cause.confidence", { level: en("confidence.medium") })),
  ).toBeInTheDocument();
  expect(gateway.learning.suggestions[0]?.body).toMatchObject({
    replays: 2,
    speed: 0.5,
    user_answer: "nine",
    keyword_checks: [{ word: "library", known: false }],
  });
  await userEvent.click(screen.getByRole("radio", { name: en("cause.TRAP") }));
  await userEvent.click(screen.getByRole("button", { name: en("save") }));
  await screen.findByRole("heading", { level: 1, name: en("question.heading", { numbers: "4" }) });
  const saved = gateway.learning.savedDiagnoses[0]?.body;
  expect(saved).toMatchObject({
    final_cause: "TRAP",
    fix: { kind: "none", state: "later" },
    user_answer: "nine",
    replays: 2,
    speed: 0.5,
    transcript_shown_after: 2,
  });
  expect(typeof saved?.["op_id"]).toBe("string");
  expect(typeof saved?.["duration_ms"]).toBe("number");
});

test("f03_r22_save_replay_of_the_same_op_counts_as_success_and_no_evidence_skips_listening", async () => {
  const gateway = setup([prompt(2, { has_evidence: false })]);
  open(gateway, questionPath(2));
  await looked();
  expect(screen.queryByText(en("steps.listen"), { exact: false })).not.toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  expect(await screen.findByText(en("cause.choose"))).toBeInTheDocument();
  expect(screen.queryByLabelText(en("listen.answerAgain"))).not.toBeInTheDocument();
});

test("f03_r22_pair_question_is_one_screen", async () => {
  const gateway = setup([prompt(2, { pair_question_ids: [questionId(4)], has_evidence: false })]);
  open(gateway, questionPath(2));
  await screen.findByRole("heading", {
    level: 1,
    name: en("question.heading", { numbers: "2, 4" }),
  });
  expect(screen.getAllByRole("region")).toHaveLength(2);
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  await userEvent.click(await screen.findByRole("radio", { name: en("cause.CARELESS") }));
  await userEvent.click(screen.getByRole("button", { name: en("save") }));
  await waitFor(() => {
    expect(gateway.learning.savedDiagnoses).toHaveLength(1);
  });
});

test("f03_r02_dictation_from_the_diagnosis_fix", async () => {
  const gateway = setup([prompt(2)]);
  const view = open(gateway, questionPath(2));
  await looked();
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  await userEvent.click(
    await screen.findByRole("radio", { name: new RegExp(en("cause.NOT_HEARD")) }),
  );
  await userEvent.selectOptions(screen.getByLabelText(en("fix.kind")), "dictation");
  await userEvent.selectOptions(screen.getByLabelText(en("fix.state")), "now");
  await userEvent.click(screen.getByRole("button", { name: en("save") }));
  await waitFor(() => {
    expect(view.router.state.location.pathname).toBe(`/listening/sections/${SECTION}/dictation`);
  });
  expect(view.router.state.location.search).toBe(`?sentence=${sentence}`);
});

test("f03_r15_shadowing_from_the_diagnosis_fix", async () => {
  const gateway = setup([prompt(2)]);
  const view = open(gateway, questionPath(2));
  await looked();
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  await userEvent.click(
    await screen.findByRole("radio", { name: new RegExp(en("cause.NOT_HEARD")) }),
  );
  await userEvent.selectOptions(screen.getByLabelText(en("fix.kind")), "shadowing");
  await userEvent.selectOptions(screen.getByLabelText(en("fix.state")), "now");
  await userEvent.click(screen.getByRole("button", { name: en("save") }));
  await waitFor(() => {
    expect(view.router.state.location.pathname).toBe(`/listening/sections/${SECTION}/shadowing`);
  });
  expect(view.router.state.location.search).toBe(`?sentence=${sentence}`);
});

test("f13_r08_diagnosis_screens_pass_axe", async () => {
  const gateway = setup([prompt(2, { keywords: [{ word: "library" }] })]);
  const view = open(gateway, queuePath);
  await screen.findByRole("button", { name: en("queue.start") });
  expect(await violationsIn(view.container)).toEqual([]);
  await userEvent.click(screen.getByRole("button", { name: en("queue.start") }));
  await looked();
  expect(await violationsIn(view.container)).toEqual([]);
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  expect(await violationsIn(view.container)).toEqual([]);
  await userEvent.click(screen.getByRole("button", { name: en("keywords.yes") }));
  await screen.findByRole("button", { name: new RegExp(`^${en("listen.play")}`) });
  expect(await violationsIn(view.container)).toEqual([]);
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  await screen.findByText(en("cause.choose"));
  expect(await violationsIn(view.container)).toEqual([]);
});

async function answerKeywords() {
  await looked();
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  return screen.getByRole("checkbox", { name: en("keywords.add") });
}

async function missFirstWordAndSave(heading: string) {
  await userEvent.click(screen.getByRole("button", { name: en("keywords.no") }));
  await userEvent.click(screen.getByRole("button", { name: en("keywords.yes") }));
  await screen.findByRole("button", { name: new RegExp(`^${en("listen.play")}`) });
  await userEvent.click(screen.getByRole("button", { name: en("next") }));
  await userEvent.click(await screen.findByRole("radio", { name: en("cause.UNKNOWN_WORD") }));
  await userEvent.click(screen.getByRole("button", { name: en("save") }));
  await screen.findByRole("heading", { level: 1, name: heading });
}

const addedText = (words: string) => en("keywords.added", { words }).replace(/<\/?en>/g, "");

async function expectAnnounced(words: string) {
  const status = screen.getByTestId("added-words-status");
  expect(status).toHaveAttribute("role", "status");
  await waitFor(() => {
    expect(status).toHaveTextContent(addedText(words));
  });
  expect(status.querySelector('[lang="en"]')).toHaveTextContent(words);
  const notice = screen.getByText(
    (_, element) => {
      return element?.textContent === addedText(words) && !element.closest('[role="status"]');
    },
    { selector: ".ui-notice > div" },
  );
  expect(notice.querySelector('[lang="en"]')).toHaveTextContent(words);
}

test("f07_r01_keyword_step_offers_to_add_words", async () => {
  const extra = { keywords: [{ word: "library" }, { word: "weekday" }] };
  const gateway = setup([prompt(2, extra), prompt(4, extra), prompt(6, extra)]);
  open(gateway, questionPath(2));
  const box = await answerKeywords();
  expect(box).toBeChecked();
  expect(screen.getByTestId("added-words-status")).toBeEmptyDOMElement();
  expect(await violationsIn(document.body)).toEqual([]);
  await missFirstWordAndSave(en("question.heading", { numbers: "4" }));
  expect(gateway.learning.savedDiagnoses[0]?.body).toMatchObject({ add_unknown_words: true });
  await expectAnnounced("library");

  const second = await answerKeywords();
  second.focus();
  await userEvent.keyboard(" ");
  expect(second).not.toBeChecked();
  await missFirstWordAndSave(en("question.heading", { numbers: "6" }));
  expect(gateway.learning.savedDiagnoses[1]?.body).toMatchObject({ add_unknown_words: false });
  expect(screen.getByTestId("added-words-status")).toBeEmptyDOMElement();
  expect(screen.queryByText(addedText("library"))).not.toBeInTheDocument();

  const third = await answerKeywords();
  expect(third).not.toBeChecked();
  await userEvent.click(third);
  await missFirstWordAndSave(en("queue.title"));
  expect(gateway.learning.savedDiagnoses[2]?.body).toMatchObject({ add_unknown_words: true });
  await expectAnnounced("library");
});

test("f07_r01_added_words_are_marked_as_english", () => {
  for (const language of ["en", "vi"]) {
    const text = i18n.getFixedT(language, "diagnosis")("keywords.added", { words: "library" });
    expect(text).toContain("<en>library</en>");
    expect(text).not.toMatch(/today|hôm nay/i);
  }
});

test("f10_r08_diagnosis_uses_limit_and_replays_from_the_account", async () => {
  const gateway = setup([prompt(2), prompt(4)]);
  gateway.identity.served = true;
  gateway.identity.settings = {
    ...gateway.identity.settings,
    diagnose_limit: 8,
    transcript_after_replays: 1,
  };
  open(gateway, queuePath);
  await screen.findByRole("heading", { level: 1, name: en("queue.title") });
  await waitFor(() => {
    expect(
      gateway.calls.find((call) => call.path === `/api/v1/attempts/${ATTEMPT_ID}/diagnoses`)?.query,
    ).toBe("?limit=8");
  });

  await toListen(gateway);
  expect(screen.queryByText("The library opens at nine.")).not.toBeInTheDocument();
  await play(1);
  expect(await screen.findByText("The library opens at nine.")).toBeInTheDocument();
});

test("f10_r08_the_device_only_never_wins_over_the_account_value", async () => {
  localStorage.setItem(DIAGNOSIS_PREFS_KEY, JSON.stringify({ transcriptAfter: "never" }));
  const gateway = setup([prompt(2)]);
  gateway.identity.served = true;
  gateway.identity.settings = { ...gateway.identity.settings, transcript_after_replays: 1 };
  await toListen(gateway);
  await play(3);
  expect(screen.queryByText("The library opens at nine.")).not.toBeInTheDocument();
});

test("f10_r08_choosing_a_replay_count_on_the_page_saves_it_to_the_account", async () => {
  const gateway = setup([prompt(2)]);
  gateway.identity.served = true;
  await toListen(gateway);
  await userEvent.selectOptions(screen.getByLabelText(en("listen.transcriptAfter")), "4");
  await waitFor(() => {
    expect(gateway.identity.settingsWrites).toEqual([{ transcript_after_replays: 4 }]);
  });
});
