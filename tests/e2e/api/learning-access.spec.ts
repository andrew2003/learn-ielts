import { randomUUID } from "node:crypto";

import { expect, test } from "@playwright/test";

import { asRecord, listField, textField } from "../src/json";
import { seedFixtureTest } from "../src/seed";
import { pooledUser } from "../src/users";
import type { SignedInUser } from "../src/users";

const LEARNING_MS = 60_000;

async function call(
  user: SignedInUser,
  method: string,
  path: string,
  body?: unknown,
  status = 200,
): Promise<Record<string, unknown>> {
  const reply = await user.client.send(method, path, {
    jar: user.jar,
    ...(body === undefined ? {} : { body }),
  });
  expect(reply.status, `${method} ${path} ${reply.text}`).toBe(status);
  return asRecord(reply.json, path);
}

/** Sits the Listening exam of a seeded test through the public API and submits it empty. */
async function sitExam(user: SignedInUser) {
  const testId = await seedFixtureTest(user.userId);
  const found = await call(user, "GET", `/api/v1/tests/${testId}`);
  const sectionId = textField(listField(found, "sections")[0], "id");
  const created = await call(
    user,
    "POST",
    "/api/v1/attempts",
    { mode: "exam", target: { type: "section", id: sectionId }, options: { device_name: "E2E" } },
    201,
  );
  const attemptId = textField(created, "id");
  const lease = textField(created, "lease_token");
  const steps = ["sound_check_passed", "audio_ready", "exam_started"];
  for (const [index, type] of steps.entries()) {
    await call(user, "POST", `/api/v1/attempts/${attemptId}/events`, {
      lease_token: lease,
      type,
      client_ts: new Date().toISOString(),
      seq: index + 1,
    });
  }
  await call(user, "POST", `/api/v1/attempts/${attemptId}/submit`, {
    lease_token: lease,
    reason: "user",
  });
  return { sectionId, attemptId };
}

interface Ids {
  attemptId: string;
  questionId: string;
  sectionId: string;
  patternId: string;
  errorId: string;
}

const facts = { replays: 0, speed: 1, keyword_checks: [], guessed: false };

/** The calls of the learning service with an id in their path. */
const calls = (ids: Ids): { method: string; path: string; body?: unknown }[] => {
  const diagnoses = `/api/v1/attempts/${ids.attemptId}/diagnoses`;
  return [
    { method: "GET", path: diagnoses },
    { method: "GET", path: `${diagnoses}/${ids.questionId}` },
    { method: "POST", path: `${diagnoses}/${ids.questionId}/suggestion`, body: facts },
    {
      method: "POST",
      path: `${diagnoses}/${ids.questionId}`,
      body: { ...facts, op_id: randomUUID(), final_cause: "CARELESS", duration_ms: 1000 },
    },
    { method: "GET", path: `/api/v1/listening/sections/${ids.sectionId}/transcript` },
    { method: "GET", path: `/api/v1/error-patterns/${ids.patternId}` },
    {
      method: "POST",
      path: `/api/v1/error-patterns/${ids.patternId}/status`,
      body: { status: "fixed" },
    },
    { method: "PATCH", path: `/api/v1/errors/${ids.errorId}`, body: { cause: "OTHER" } },
    { method: "POST", path: `/api/v1/errors/${ids.errorId}/dispute`, body: {} },
    { method: "DELETE", path: `/api/v1/errors/${ids.errorId}/dispute` },
  ];
};

test("f03_r06_f09_r01_user_b_cannot_reach_user_a_diagnoses_and_errors", async () => {
  const userA = await pooledUser("first");
  const userB = await pooledUser("second");
  const { sectionId, attemptId } = await sitExam(userA);

  const queuePath = `/api/v1/attempts/${attemptId}/diagnoses`;
  let queue: Record<string, unknown>[] = [];
  await expect
    .poll(
      async () => {
        const reply = await userA.client.send("GET", queuePath, { jar: userA.jar });
        if (reply.status === 200) {
          queue = listField(reply.json, "queue");
        }
        return queue.length;
      },
      { timeout: LEARNING_MS },
    )
    .toBeGreaterThan(0);

  const list = await call(userA, "GET", "/api/v1/error-patterns?tab=all");
  const patternId = textField(listField(list, "items")[0], "id");
  const patternPath = `/api/v1/error-patterns/${patternId}`;
  const before = await call(userA, "GET", patternPath);
  const ids: Ids = {
    attemptId,
    questionId: textField(queue[0], "question_id"),
    sectionId,
    patternId,
    errorId: textField(listField(before, "items")[0], "id"),
  };
  const unknownIds: Ids = {
    attemptId: randomUUID(),
    questionId: randomUUID(),
    sectionId: randomUUID(),
    patternId: randomUUID(),
    errorId: randomUUID(),
  };

  const unknown = calls(unknownIds);
  for (const [index, request] of calls(ids).entries()) {
    const options = {
      jar: userB.jar,
      ...(request.body === undefined ? {} : { body: request.body }),
    };
    const theirs = await userB.client.send(request.method, request.path, options);
    const missing = await userB.client.send(request.method, unknown[index]?.path ?? "", options);
    const label = `${request.method} ${request.path}`;
    expect(theirs.status, `${label} ${theirs.text}`).toBe(404);
    expect(theirs.contentType, label).toContain("application/problem+json");
    expect(missing.status, label).toBe(404);
    for (const field of ["status", "type", "title", "code"]) {
      expect(asRecord(theirs.json, "answer")[field], `${label} ${field}`).toEqual(
        asRecord(missing.json, "answer")[field],
      );
    }
  }

  for (const path of [
    queuePath,
    `${queuePath}/${ids.questionId}`,
    `/api/v1/listening/sections/${sectionId}/transcript`,
  ]) {
    await call(userA, "GET", path);
  }
  expect(await call(userA, "GET", patternPath)).toEqual(before);
});
