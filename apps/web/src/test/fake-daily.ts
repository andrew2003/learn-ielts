import type { LearningComponents } from "@learn-ielts/api";

import { problemBody } from "./fake-content";

type Schemas = LearningComponents["schemas"];
export type FakeDailySession = Schemas["DailySession"];
export type FakeDailyItem = Schemas["DailyItem"];
export type FakeStudyPlan = Schemas["StudyPlan"];
export type FakeGuided = Schemas["GuidedSession"];

const ID = "0192e1b4-2a6d-7c80-8f44-";
export const dailyItemId = (n: number) => `${ID}6b7a9c2d${String(n).padStart(4, "0")}`;
export const GUIDED_ID = `${ID}6b7a9c2e0001`;

export function makeDailyItem(n: number, overrides: Partial<FakeDailyItem> = {}): FakeDailyItem {
  return {
    item_id: dailyItemId(n),
    kind: "vocab_review",
    title: null,
    minutes: 5,
    reason: { code: "REVIEW_DUE", params: { count: 12 } },
    state: "pending",
    position: null,
    target: { topic_code: null, section_id: null, pattern_id: null },
    ...overrides,
  };
}

export function makeDailySession(
  items: FakeDailyItem[],
  overrides: Partial<FakeDailySession> = {},
): FakeDailySession {
  return {
    date: "2026-12-22",
    state: "planned",
    minutes_planned: 30,
    light: false,
    items,
    minutes_this_week: 45,
    due_words: 12,
    exam_in_days: null,
    ...overrides,
  };
}

export function makeGuided(overrides: Partial<FakeGuided> = {}): FakeGuided {
  return {
    session_id: GUIDED_ID,
    state: "open",
    step: "keywords",
    position_ms: 0,
    steps: [
      { step: "keywords", minutes: 3 },
      { step: "listen", minutes: 4 },
      { step: "diagnose", minutes: 6 },
      { step: "fix", minutes: 5 },
      { step: "wrap_up", minutes: 2 },
    ],
    test_id: `${ID}6b7a9c2f0001`,
    version_id: `${ID}6b7a9c2f0002`,
    section_id: `${ID}6b7a9c2f0003`,
    part: 1,
    attempt_id: null,
    keywords: [],
    previous: null,
    result: null,
    reason: { code: "NEXT_PART", params: {} },
    ...overrides,
  };
}

function reply(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
      ...headers,
    },
  });
}

const problem = (status: number, code: string, errors?: { field: string; code: string }[]) =>
  reply(status, problemBody({ status, code, ...(errors === undefined ? {} : { errors }) }));

/** The daily session, study plan and guided session of the fake server. */
export class FakeDaily {
  session: FakeDailySession = makeDailySession([]);
  version = 1;
  plan: FakeStudyPlan = {
    sessions_per_week: 5,
    minutes: 20,
    target_date: null,
    source: "suggested",
    reasons: [{ code: "NO_BANDS", params: {} }],
    warnings: [],
  };
  guided: FakeGuided | null = makeGuided();
  guidedVersion = 1;
  /** An exam is open: every guided call is refused. */
  examOpen = false;
  readonly patches: { ops: Schemas["DailyOp"][]; ifMatch: string | null }[] = [];
  readonly progress: { itemId: string; state: string }[] = [];
  readonly planWrites: Record<string, unknown>[] = [];
  readonly guidedPatches: { body: Record<string, unknown>; ifMatch: string | null }[] = [];

  private etag(version: number): Record<string, string> {
    return { ETag: `"${String(version)}"` };
  }

  private answer(): Response {
    return reply(200, this.session, this.etag(this.version));
  }

  private guidedAnswer(status = 200): Response {
    return reply(status, this.guided, this.etag(this.guidedVersion));
  }

  handle(method: string, url: URL, body: unknown, headers: Headers): Response | null {
    const input = (body ?? {}) as Record<string, unknown>;
    const path = url.pathname;
    if (path === "/api/v1/daily-session") {
      if (method === "GET") {
        return this.answer();
      }
      const ifMatch = headers.get("If-Match");
      const ops = input["ops"] as Schemas["DailyOp"][];
      this.patches.push({ ops, ifMatch });
      if (ifMatch !== `"${String(this.version)}"`) {
        return problem(412, "PRECONDITION_FAILED");
      }
      this.apply(ops);
      this.version += 1;
      return this.answer();
    }
    if (path === "/api/v1/daily-session/rebuild") {
      this.version += 1;
      this.session = {
        ...this.session,
        minutes_planned: (input["minutes"] as number | undefined) ?? this.session.minutes_planned,
      };
      return this.answer();
    }
    const progress = /^\/api\/v1\/daily-session\/items\/([^/]+)\/progress$/.exec(path);
    if (progress !== null) {
      return this.save(progress[1] ?? "", String(input["state"]));
    }
    if (path === "/api/v1/study-plan") {
      if (method === "GET") {
        return reply(200, this.plan);
      }
      this.planWrites.push(input);
      this.plan = {
        ...this.plan,
        sessions_per_week: input["sessions_per_week"] as number,
        minutes: input["minutes"] as number,
        target_date: (input["target_date"] as string | null | undefined) ?? null,
        source: "user",
        reasons: [],
      };
      return reply(200, this.plan);
    }
    return this.guidedRoute(method, path, input, headers);
  }

  private guidedRoute(
    method: string,
    path: string,
    input: Record<string, unknown>,
    headers: Headers,
  ): Response | null {
    const one = /^\/api\/v1\/guided-sessions\/([^/]+)$/.exec(path);
    if (path !== "/api/v1/guided-sessions" && one === null) {
      return null;
    }
    if (this.examOpen) {
      return problem(409, "EXAM_IN_PROGRESS");
    }
    if (one === null) {
      return this.guided === null ? problem(404, "NO_CONTENT") : this.guidedAnswer(201);
    }
    if (this.guided === null || this.guided.session_id !== one[1]) {
      return problem(404, "NOT_FOUND");
    }
    if (method === "GET") {
      return this.guidedAnswer();
    }
    const ifMatch = headers.get("If-Match");
    this.guidedPatches.push({ body: input, ifMatch });
    if (ifMatch !== `"${String(this.guidedVersion)}"`) {
      return problem(412, "PRECONDITION_FAILED");
    }
    const { finished, ...rest } = input;
    this.guided = {
      ...this.guided,
      ...(rest as Partial<FakeGuided>),
      ...(finished === true ? { state: "finished" as const } : {}),
    };
    this.guidedVersion += 1;
    return this.guidedAnswer();
  }

  private save(itemId: string, state: string): Response {
    const found = this.session.items.find((item) => item.item_id === itemId);
    if (found === undefined) {
      return problem(404, "NOT_FOUND");
    }
    if (found.state === "done" && state !== "done") {
      return problem(422, "VALIDATION_FAILED", [{ field: "state", code: "ALREADY_DONE" }]);
    }
    this.progress.push({ itemId, state });
    const items = this.session.items.map((item): FakeDailyItem => {
      if (item.item_id === itemId) {
        return { ...item, state: state as FakeDailyItem["state"] };
      }
      return state === "in_progress" && item.state === "in_progress"
        ? { ...item, state: "paused" }
        : item;
    });
    this.session = {
      ...this.session,
      items,
      state: items.every((item) => item.state === "done") ? "done" : "in_progress",
    };
    this.version += 1;
    return this.answer();
  }

  private apply(ops: Schemas["DailyOp"][]): void {
    let items = [...this.session.items];
    for (const op of ops) {
      if (op.op === "remove" || op.op === "defer") {
        items = items.filter((item) => item.item_id !== op.item_id);
      } else if (op.op === "add") {
        items.push(
          makeDailyItem(50 + items.length, {
            kind: op.kind,
            minutes: op.minutes ?? 10,
            reason: { code: "ADDED_BY_YOU", params: {} },
          }),
        );
      } else if (op.op === "replace") {
        items = items.map((item) =>
          item.item_id === op.item_id ? { ...item, kind: op.kind } : item,
        );
      } else {
        const moved = items.find((item) => item.item_id === op.item_id);
        items = items.filter((item) => item.item_id !== op.item_id);
        if (moved !== undefined) {
          items.splice(op.to_index, 0, moved);
        }
      }
    }
    this.session = { ...this.session, items };
  }
}
