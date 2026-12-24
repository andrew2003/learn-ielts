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
