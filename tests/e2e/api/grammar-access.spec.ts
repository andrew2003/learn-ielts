import { randomUUID } from "node:crypto";

import { expect, test } from "@playwright/test";

import type { Reply } from "../src/http";
import { asRecord, listField, textField } from "../src/json";
import { seedFixtureTest } from "../src/seed";
import { pooledUser } from "../src/users";
import type { SignedInUser } from "../src/users";

const TOPIC = "GR-1-03";
const UNKNOWN_TOPIC = "GR-9-99";

interface Call {
  method: string;
  path: string;
  body?: unknown;
  headers?: Record<string, string>;
}

interface Ids {
  sessionId: string;
  exerciseId: string;
  answerId: string;
  itemId: string;
  guidedId: string;
  /** The `ETag` the owner holds; a change of the guided session is refused without one. */
  guidedTag: string;
}

function send(user: SignedInUser, { method, path, body, headers }: Call): Promise<Reply> {
  return user.client.send(method, path, {
    jar: user.jar,
    ...(body === undefined ? {} : { body }),
    ...(headers === undefined ? {} : { headers }),
  });
}

async function call(
  user: SignedInUser,
  method: string,
  path: string,
  body?: unknown,
  statuses: number[] = [200],
): Promise<Record<string, unknown>> {
  const reply = await send(user, { method, path, body });
  expect(statuses, `${method} ${path} ${reply.text}`).toContain(reply.status);
  return asRecord(reply.json, path);
}

/** The calls on a learner's own records, each with a body the owner could send. */
function calls({ sessionId, exerciseId, answerId, itemId, guidedId, guidedTag }: Ids): Call[] {
  const session = `/api/v1/grammar/sessions/${sessionId}`;
  const dispute = `/api/v1/grammar/answers/${answerId}/dispute`;
  const guided = `/api/v1/guided-sessions/${guidedId}`;
  return [
    { method: "GET", path: session },
    { method: "PATCH", path: session, body: { step: "rule" } },
    {
      method: "POST",
      path: `${session}/answers`,
      body: { op_id: randomUUID(), exercise_id: exerciseId, value: "I work every day." },
    },
    { method: "POST", path: dispute },
    { method: "DELETE", path: dispute },
    {
      method: "POST",
      path: `/api/v1/daily-session/items/${itemId}/progress`,
      body: { state: "in_progress" },
    },
    { method: "GET", path: guided },
    {
      method: "PATCH",
      path: guided,
      body: { position_ms: 1000 },
      headers: { "If-Match": guidedTag },
    },
  ];
}

function expectSameNotFound(theirs: Reply, missing: Reply, label: string): void {
  expect(theirs.status, `${label} ${theirs.text}`).toBe(404);
  expect(theirs.contentType, label).toContain("application/problem+json");
  expect(missing.status, label).toBe(404);
  for (const field of ["status", "type", "title", "code"]) {
    expect(asRecord(theirs.json, "answer")[field], `${label} ${field}`).toEqual(
      asRecord(missing.json, "answer")[field],
    );
  }
}

function startSession(user: SignedInUser): Promise<Record<string, unknown>> {
  const body = { topic_code: TOPIC, mode: "lesson" };
  return call(user, "POST", "/api/v1/grammar/sessions", body, [200, 201]);
}

const exerciseIds = (session: Record<string, unknown>) =>
  listField(session, "exercises")
    .filter((item) => item["kind"] !== "own_sentence")
    .map((item) => textField(item, "exercise_id"));

/** A grammar session with one sentence of the learner's own in it, a daily task and a lesson. */
async function makeStudyRecords(user: SignedInUser): Promise<Ids> {
  await seedFixtureTest(user.userId);
  const session = await startSession(user);
  const sessionId = textField(session, "session_id");
  const own = listField(session, "exercises").find((item) => item["kind"] === "own_sentence");
  const exerciseId = textField(own, "exercise_id");
  const answer = await call(
    user,
    "POST",
    `/api/v1/grammar/sessions/${sessionId}/answers`,
    { op_id: randomUUID(), exercise_id: exerciseId, value: "My sister works in a bank." },
    [200, 202],
  );
  const today = await call(user, "GET", "/api/v1/daily-session");
  const guided = await call(
    user,
    "POST",
    "/api/v1/guided-sessions",
    { skill: "listening" },
    [200, 201],
  );
  const guidedId = textField(guided, "session_id");
  const read = await send(user, { method: "GET", path: `/api/v1/guided-sessions/${guidedId}` });
  return {
    sessionId,
    exerciseId,
    answerId: textField(answer, "answer_id"),
    itemId: textField(listField(today, "items")[0], "item_id"),
    guidedId,
    guidedTag: String(read.headers["etag"]),
  };
}

/** What the owner reads. The comment on the sentence arrives by itself, so it is left out. */
async function snapshot(user: SignedInUser, ids: Ids) {
  const session = await call(user, "GET", `/api/v1/grammar/sessions/${ids.sessionId}`);
  return {
    session: {
      ...session,
      answers: listField(session, "answers").map((answer) => ({ ...answer, feedback: null })),
    },
    today: await call(user, "GET", "/api/v1/daily-session"),
    guided: await call(user, "GET", `/api/v1/guided-sessions/${ids.guidedId}`),
  };
}

test("f08_r01_f10_r02_user_b_cannot_reach_user_a_study_records", async () => {
  const userA = await pooledUser("first");
  const userB = await pooledUser("second");
  const ids = await makeStudyRecords(userA);
  const before = await snapshot(userA, ids);

  const unknown = calls({
    ...ids,
    sessionId: randomUUID(),
    answerId: randomUUID(),
    itemId: randomUUID(),
    guidedId: randomUUID(),
  });
  for (const [index, request] of calls(ids).entries()) {
    const theirs = await send(userB, request);
    const missing = await send(userB, unknown[index] as Call);
    expectSameNotFound(theirs, missing, `${request.method} ${request.path}`);
  }

  // A lesson is shared by everybody: an unknown one is missing for the owner too.
  const lesson = (topic: string): Call => ({
    method: "GET",
    path: `/api/v1/grammar/topics/${topic}/lesson`,
  });
  expectSameNotFound(
    await send(userB, lesson(UNKNOWN_TOPIC)),
    await send(userA, lesson(UNKNOWN_TOPIC)),
    `GET lesson of ${UNKNOWN_TOPIC}`,
  );
  expect((await send(userB, lesson(TOPIC))).status).toBe(200);

  const report = (exerciseId: string): Call => ({
    method: "POST",
    path: `/api/v1/grammar/exercises/${exerciseId}/report`,
    body: { reason: "typo" },
  });
  const nowhere = report(randomUUID());
  expectSameNotFound(
    await send(userB, nowhere),
    await send(userA, nowhere),
    "POST report of an unknown exercise",
  );
  // Only an exercise the reporter was given can be reported: B meets it in a session of their own.
  const given = exerciseIds(await startSession(userB));
  const shared = exerciseIds(before.session).find((id) => given.includes(id));
  expect(shared, "an exercise both sessions have").toBeDefined();
  const reported = await send(userB, report(shared ?? ""));
  expect(reported.status, reported.text).toBe(204);

  expect(await snapshot(userA, ids)).toEqual(before);
});
