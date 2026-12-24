import { randomUUID } from "node:crypto";

import { expect, test } from "@playwright/test";

import { textField } from "../src/json";
import { seedFixtureTest } from "../src/seed";
import { pooledUser } from "../src/users";
import type { SignedInUser } from "../src/users";

let learner: SignedInUser;
let testId: string;

test.beforeAll(async () => {
  learner = await pooledUser("first");
  testId = await seedFixtureTest(learner.userId);
});

async function ownTest(): Promise<unknown> {
  const reply = await learner.client.send("GET", `/api/v1/tests/${testId}`, { jar: learner.jar });
  expect(reply.status, reply.text).toBe(200);
  return reply.json;
}

test("f14_r08_a_learner_gets_403_on_admin_content_calls", async () => {
  const before = await ownTest();
  // A learner is never told the id of a queue item; the role is checked before the id is read.
  const item = `/api/v1/admin/content/queue/${randomUUID()}`;
  const shared = `/api/v1/admin/content/tests/${testId}`;
  const calls: readonly { method: string; path: string; body?: unknown }[] = [
    { method: "GET", path: "/api/v1/admin/content/queue" },
    { method: "GET", path: item },
    { method: "POST", path: `${item}/claim` },
    { method: "POST", path: `${item}/decision`, body: { decision: "approve" } },
    { method: "POST", path: `${shared}/takedown`, body: { reason: "not mine to take down" } },
    { method: "POST", path: `${shared}/restore` },
  ];

  for (const call of calls) {
    const reply = await learner.client.send(call.method, call.path, {
      jar: learner.jar,
      ...(call.body === undefined ? {} : { body: call.body }),
    });
    const label = `${call.method} ${call.path}`;
    expect(reply.status, `${label}: ${reply.text}`).toBe(403);
    expect(reply.contentType, label).toContain("application/problem+json");
    expect(textField(reply.json, "code"), label).toBe("FORBIDDEN");
  }

  expect(await ownTest()).toEqual(before);
});

test("f14_r07_a_learner_gets_403_on_admin_ai_calls", async () => {
  const task = `/api/v1/admin/ai/tasks/tts.synthesize`;
  const voices = () => learner.client.send("GET", "/api/v1/voices", { jar: learner.jar });
  const before = await voices();
  expect(before.status).toBe(200);

  const profile = { provider: "piper", model: "another-model", prompt_version: 1, mode: "now" };
  const calls: { method: string; path: string; body?: unknown }[] = [
    { method: "GET", path: "/api/v1/admin/ai/tasks" },
    { method: "GET", path: "/api/v1/admin/ai/providers" },
    { method: "GET", path: `${task}/profiles` },
    { method: "POST", path: `${task}/profiles`, body: profile },
    { method: "POST", path: `${task}/profiles/1/advance`, body: { expected_stage: "draft" } },
    { method: "POST", path: `${task}/profiles/1/discard`, body: {} },
    { method: "GET", path: `${task}/profiles/1/impact` },
    { method: "POST", path: `${task}/rollback`, body: {} },
    { method: "PUT", path: `${task}/fallback`, body: { version: null } },
  ];
  for (const { method, path, body } of calls) {
    const reply = await learner.client.send(method, path, { jar: learner.jar, body });
    expect(reply.status, `${method} ${path}`).toBe(403);
    expect(reply.contentType).toContain("application/problem+json");
    expect(textField(reply.json, "code")).toBe("FORBIDDEN");
  }

  const after = await voices();
  expect(after.status).toBe(200);
  expect(after.json).toEqual(before.json);
});
