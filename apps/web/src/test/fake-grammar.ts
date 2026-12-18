import type { LearningComponents } from "@learn-ielts/api";

import { problemBody } from "./fake-content";

type Schemas = LearningComponents["schemas"];
export type FakeTodayItem = Schemas["GrammarTodayItem"];
export type FakeTopic = Schemas["GrammarTopicSummary"];
export type FakeLesson = Schemas["GrammarLesson"];
export type FakeExercise = Schemas["GrammarExercise"];
export type FakeAnswer = Schemas["GrammarAnswer"];
export type FakeSession = Schemas["GrammarSession"];
type Kind = Schemas["ExerciseKind"];

export const exerciseId = (n: number) =>
  `0192e1b4-2a6d-7c80-8f44-6b7a9d0e${String(n).padStart(4, "0")}`;
const sessionId = (n: number) => `0192e1b4-2a6d-7c80-8f44-6b7a9d0f${String(n).padStart(4, "0")}`;
const answerId = (n: number) => `0192e1b4-2a6d-7c80-8f44-6b7a9d10${String(n).padStart(4, "0")}`;

/** What the server knows about one exercise; the learner sees only `exercise`. */
export interface ExerciseSpec {
  exercise: FakeExercise;
  accepted: string[];
  explanation: Schemas["LocalizedText"];
}

const text = (en: string): Schemas["LocalizedText"] => ({ vi: `${en} (vi)`, en });

export function makeExercise(
  n: number,
  kind: Kind = "choose_answer",
  overrides: Partial<FakeExercise> = {},
): ExerciseSpec {
  const base: Record<Kind, Partial<FakeExercise>> = {
    choose_answer: { text: "She is ___ engineer.", options: ["a", "an", "the"] },
    fill_blank: { text: "She ___ to school every day." },
    verb_form: { text: "He ___ (go) home early." },
    fix_error: { text: "She go to school." },
    reorder: { text: null, pieces: ["to", "school", "She", "goes"] },
    combine: { text: "It was raining.\nWe stayed at home." },
    rewrite: { text: "She is tall. Rewrite using 'so'." },
    own_sentence: { text: null },
  };
  const accepted: Record<Kind, string[]> = {
    choose_answer: ["an"],
    fill_blank: ["goes"],
    verb_form: ["goes"],
    fix_error: ["She goes to school."],
    reorder: ["She goes to school"],
    combine: ["It was raining so we stayed at home."],
    rewrite: ["She is so tall."],
    own_sentence: [],
  };
  return {
    exercise: {
      exercise_id: exerciseId(n),
      kind,
      instruction: text(`Instruction ${kind}`),
      text: null,
      options: [],
      pieces: [],
      origin: "ai_checked",
      ...base[kind],
      ...overrides,
    },
    accepted: accepted[kind],
    explanation: text(`Because ${kind} ${String(n)}`),
  };
}

export function makeTopic(code: string, overrides: Partial<FakeTopic> = {}): FakeTopic {
  return {
    code,
    level: Number(code.split("-")[1] ?? 1),
    title: { vi: `Chu de ${code}`, en: `Topic ${code}` },
    error_codes: [],
    prerequisites: [],
    available: true,
    mastery: "not_started",
    next_review_at: null,
    ...overrides,
  };
}

export function makeLesson(code: string, overrides: Partial<FakeLesson> = {}): FakeLesson {
  return {
    topic_code: code,
    version: 1,
    level: 2,
    title: { vi: `Chu de ${code}`, en: `Topic ${code}` },
    origin: "ai_checked",
    examples: [
      { sentence: "Example one.", translation_vi: "Vi du mot.", from_your_work: false },
      { sentence: "Example two.", translation_vi: null, from_your_work: true },
    ],
    rule: text("The rule text."),
    common_mistakes: [{ wrong: "She go.", right: "She goes.", note: text("Add -s.") }],
    use_task: text("Write two sentences."),
    sources: [{ title: "English Grammar", url: "https://en.wikibooks.org/wiki/English_Grammar" }],
    ...overrides,
  };
}

export function makeToday(
  code: string,
  kind: FakeTodayItem["kind"] = "new_lesson",
  overrides: Partial<FakeTodayItem> = {},
): FakeTodayItem {
  return {
    kind,
    topic_code: code,
    title: { vi: `Chu de ${code}`, en: `Topic ${code}` },
    mastery: "not_started",
    minutes: 10,
    reason: { code: "NEXT_TOPIC", params: {} },
    ...overrides,
  };
}

function reply(status: number, body: unknown): Response {
  return status === 204
    ? new Response(null, { status })
    : new Response(JSON.stringify(body), {
        status,
        headers: {
          "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
        },
      });
}

const problem = (status: number, code: string, errors?: { field: string; code: string }[]) =>
  reply(status, problemBody({ status, code, ...(errors === undefined ? {} : { errors }) }));

interface Held {
  id: string;
  topic: string;
  mode: Schemas["GrammarSessionMode"];
  step: Schemas["LessonStep"];
  finished: boolean;
  answers: FakeAnswer[];
  ops: Map<string, FakeAnswer>;
  polls: number;
}

/** The grammar routes of the fake server, following the contract. Refusals are scripted on the gateway. */
export class FakeGrammar {
  today: Schemas["GrammarToday"] = { items: [], resume: null };
  topics: FakeTopic[] = [];
  orderMode: Schemas["TopicOrderMode"] = "map";
  lessons = new Map<string, FakeLesson>();
  specs: ExerciseSpec[] = [
    makeExercise(1),
    makeExercise(2, "fill_blank"),
    makeExercise(3, "reorder"),
  ];
  ownSentences: ExerciseSpec[] = [];
  /** How many reads of the session pass before an own sentence is commented. */
  pollsToDone = 2;
  feedbackState: "done" | "failed" = "done";
  needsCheck = false;
  /** The next order change is refused. */
  refuseOrder = false;
  /** The session was finished elsewhere: the next read finds it so. */
  finishOnRead = false;
  /** The step of a session that is started new. */
  startStep: Schemas["LessonStep"] = "examples";
  startAnswers: FakeAnswer[] = [];
  /** Exercises of a game round by mode; fewer than 4 means the topic is not enough. */
  gameSpecs: Partial<Record<Schemas["GrammarSessionMode"], ExerciseSpec[]>> = {};
  /** The next start of a game answers 404 with this code. */
  gameStartCode: string | null = null;
  placement: {
    state: "not_done" | "done" | "skipped";
    level: number | null;
    specs: ExerciseSpec[];
  } = { state: "not_done", level: null, specs: [] };
  /** The placement calls answer this status when set. */
  placementStatus: number | null = null;
  readonly placed: Record<string, unknown>[] = [];
  readonly started: Record<string, unknown>[] = [];
  readonly answered: Record<string, unknown>[] = [];
  readonly patches: Record<string, unknown>[] = [];
  readonly reports: { exercise: string; body: Record<string, unknown> }[] = [];
  readonly orders: Record<string, unknown>[] = [];
  readonly searches: string[] = [];
  readonly sessions: Held[] = [];
  readonly disputes: string[] = [];
  readonly withdrawals: string[] = [];

  private specsOf(mode: Schemas["GrammarSessionMode"]): ExerciseSpec[] {
    return mode === "game_fix_error" || mode === "game_reorder"
      ? (this.gameSpecs[mode] ?? [])
      : [...this.specs, ...this.ownSentences];
  }

  /** The body of the session answer as the learner's device receives it. */
  view(held: Held): FakeSession {
    const exercises = this.specsOf(held.mode).map((spec) => spec.exercise);
    return {
      session_id: held.id,
      topic_code: held.topic,
      mode: held.mode,
      lesson_version: 1,
      step: held.step,
      state: held.finished ? "finished" : "open",
      exercises,
      answers: held.answers,
      summary: held.finished
        ? {
            answered: held.answers.length,
            correct: held.answers.filter((a) => a.correct === true).length,
            mastery_before: "not_started",
            mastery_after: "learning",
            next_review_at: "2026-12-20T02:00:00Z",
          }
        : null,
    };
  }

  handle(method: string, url: URL, body: unknown): Response | null {
    const path = url.pathname.replace("/api/v1", "");
    const input = (body ?? {}) as Record<string, unknown>;
    if (!path.startsWith("/grammar/")) {
      return null;
    }
    if (path === "/grammar/today") {
      return reply(200, this.today);
    }
    if (path === "/grammar/topics") {
      return reply(200, { order_mode: this.orderMode, items: this.topics });
    }
    if (path === "/grammar/order") {
      return this.order(input);
    }
    if (path === "/grammar/placement") {
      return this.place(method, input);
    }
    if (path === "/grammar/search") {
      return this.search(url.searchParams.get("q") ?? "");
    }
    const lesson = /^\/grammar\/topics\/([^/]+)\/lesson$/.exec(path);
    if (lesson !== null) {
      const found = this.lessons.get(lesson[1] ?? "");
      return found === undefined ? problem(404, "NOT_FOUND") : reply(200, found);
    }
    if (path === "/grammar/sessions") {
      return this.start(input);
    }
    const one = /^\/grammar\/sessions\/([^/]+)(\/answers)?$/.exec(path);
    if (one !== null) {
      const held = this.sessions.find((item) => item.id === one[1]);
      if (held === undefined) {
        return problem(404, "NOT_FOUND");
      }
      if (one[2] !== undefined) {
        return this.answer(held, input);
      }
      return method === "GET" ? this.read(held) : this.patch(held, input);
    }
    const dispute = /^\/grammar\/answers\/([^/]+)\/dispute$/.exec(path);
    if (dispute !== null) {
      return this.dispute(method, dispute[1] ?? "");
    }
    const report = /^\/grammar\/exercises\/([^/]+)\/report$/.exec(path);
    if (report !== null) {
      this.reports.push({ exercise: report[1] ?? "", body: input });
      return reply(204, null);
    }
    return null;
  }

  private order(input: Record<string, unknown>): Response {
    this.orders.push(input);
    if (this.refuseOrder) {
      this.refuseOrder = false;
      return problem(422, "VALIDATION_FAILED", [{ field: "topic_codes", code: "UNKNOWN_TOPIC" }]);
    }
    const mode = input["mode"] as Schemas["TopicOrderMode"];
    this.orderMode = mode;
    const codes = input["topic_codes"] as string[] | undefined;
    if (mode === "custom" && codes !== undefined) {
      this.topics = codes.flatMap((code) => this.topics.filter((topic) => topic.code === code));
    }
    return reply(200, { mode, topic_codes: this.topics.map((topic) => topic.code) });
  }

  private place(method: string, input: Record<string, unknown>): Response {
    if (this.placementStatus !== null) {
      return problem(this.placementStatus, this.placementStatus === 404 ? "NOT_FOUND" : "INTERNAL");
    }
    if (method === "GET") {
      return reply(200, {
        state: this.placement.state,
        level: this.placement.level,
        questions:
          this.placement.state === "not_done" ? this.placement.specs.map((s) => s.exercise) : [],
      });
    }
    this.placed.push(input);
    const answers =
      (input["answers"] as { exercise_id: string; value: string | string[] }[] | undefined) ?? [];
    this.placement.state = input["skip"] === true ? "skipped" : "done";
    this.placement.level = input["skip"] === true ? null : Math.max(1, Math.min(4, answers.length));
    return reply(200, { state: this.placement.state, level: this.placement.level });
  }

  private search(q: string): Response {
    this.searches.push(q);
    const needle = q.trim().toLowerCase();
    const items = this.topics.flatMap((topic) => {
      const byCode = topic.error_codes.some((code) => code.toLowerCase() === needle);
      const byWord = (topic.title.en ?? "").toLowerCase().includes(needle);
      if (!byCode && !byWord) {
        return [];
      }
      return [
        {
          topic_code: topic.code,
          title: topic.title,
          level: topic.level,
          available: topic.available,
          matched: byCode ? ("error_code" as const) : ("keyword" as const),
        },
      ];
    });
    return reply(200, { items });
  }

  private start(input: Record<string, unknown>): Response {
    this.started.push(input);
    const topic = String(input["topic_code"]);
    const mode = input["mode"] as Schemas["GrammarSessionMode"];
    const open = this.sessions.find(
      (item) => item.topic === topic && item.mode === mode && !item.finished,
    );
    if (open !== undefined) {
      return reply(200, this.view(open));
    }
    const isGame = mode === "game_fix_error" || mode === "game_reorder";
    if (isGame && (this.gameStartCode !== null || this.specsOf(mode).length < 4)) {
      return problem(404, this.gameStartCode ?? "NOT_ENOUGH_EXERCISES");
    }
    const held: Held = {
      id: sessionId(this.sessions.length + 1),
      topic,
      mode,
      step: mode === "lesson" ? this.startStep : "practice",
      finished: false,
      answers: [...this.startAnswers],
      ops: new Map(),
      polls: 0,
    };
    this.sessions.push(held);
    return reply(201, this.view(held));
  }

  private read(held: Held): Response {
    held.polls += 1;
    if (this.finishOnRead) {
      held.finished = true;
      held.step = "wrap_up";
    }
    held.answers = held.answers.map((answer) =>
      answer.feedback?.state === "pending" && held.polls >= this.pollsToDone
        ? { ...answer, feedback: this.comment(answer) }
        : answer,
    );
    return reply(200, this.view(held));
  }

  private comment(answer: FakeAnswer): Schemas["SentenceFeedback"] {
    const value = typeof answer.value === "string" ? answer.value : answer.value.join(" ");
    return {
      state: this.feedbackState,
      needs_check: this.needsCheck,
      issues:
        this.feedbackState === "failed"
          ? []
          : [
              {
                quote: value.split(" ")[1] ?? value,
                error_code: "SVA-01",
                correction: "goes",
                explanation: text("The verb needs -es."),
              },
            ],
      ai: true,
    };
  }

  private patch(held: Held, input: Record<string, unknown>): Response {
    this.patches.push(input);
    if (held.finished) {
      return problem(409, "SESSION_FINISHED");
    }
    if ((held.mode === "game_fix_error" || held.mode === "game_reorder") && "step" in input) {
      return problem(422, "VALIDATION_FAILED", [{ field: "step", code: "NOT_ALLOWED" }]);
    }
    if (input["finished"] === true) {
      held.finished = true;
      held.step = "wrap_up";
    } else if (typeof input["step"] === "string") {
      held.step = input["step"] as Schemas["LessonStep"];
    }
    return reply(200, this.view(held));
  }

  private answer(held: Held, input: Record<string, unknown>): Response {
    this.answered.push(input);
    if (held.finished) {
      return problem(409, "SESSION_FINISHED");
    }
    const opId = String(input["op_id"]);
    const stored = held.ops.get(opId);
    if (stored !== undefined) {
      return reply(stored.feedback?.state === "pending" ? 202 : 200, stored);
    }
    const spec = this.specsOf(held.mode).find(
      (item) => item.exercise.exercise_id === input["exercise_id"],
    );
    if (spec === undefined) {
      return problem(422, "VALIDATION_FAILED", [{ field: "exercise_id", code: "NOT_IN_SESSION" }]);
    }
    const value = input["value"] as string | string[];
    const own = spec.exercise.kind === "own_sentence";
    const joined = (Array.isArray(value) ? value.join(" ") : value).trim().toLowerCase();
    const made: FakeAnswer = {
      answer_id: answerId(held.answers.length + 1),
      exercise_id: spec.exercise.exercise_id,
      value,
      correct: own ? null : spec.accepted.some((item) => item.toLowerCase() === joined),
      accepted: own ? [] : spec.accepted,
      explanation: own ? null : spec.explanation,
      error_code: null,
      feedback: own ? { state: "pending", needs_check: false, issues: [], ai: true } : null,
      disputed: false,
    };
    held.answers.push(made);
    held.ops.set(opId, made);
    return reply(own ? 202 : 200, made);
  }

  private dispute(method: string, id: string): Response {
    for (const held of this.sessions) {
      const found = held.answers.find((answer) => answer.answer_id === id);
      if (found === undefined) {
        continue;
      }
      if (method === "POST") {
        if (found.feedback === null) {
          return problem(409, "NO_FEEDBACK");
        }
        this.disputes.push(id);
        found.disputed = true;
      } else {
        this.withdrawals.push(id);
        found.disputed = false;
      }
      return reply(204, null);
    }
    return problem(404, "NOT_FOUND");
  }
}
