import { randomUUID } from "node:crypto";

import { expect, test } from "@playwright/test";

import { operationKey, privateOperations, readContract } from "../src/access/contract";
import { CookieJar } from "../src/cookies";
import { readEnv } from "../src/env";
import { createClient } from "../src/http";
import { asRecord, textField } from "../src/json";
import { pooledUser, signIn } from "../src/users";

const gateway = () => createClient(readEnv().gatewayUrl);

function concretePath(path: string): string {
  return path.replace(/\{[^}]+\}/g, () => randomUUID());
}

test("f10_r03_every_secured_operation_refuses_no_token_and_a_fake_token", async () => {
  const client = gateway();
  const operations = privateOperations(readContract());
  expect(operations.length).toBeGreaterThan(0);
  for (const operation of operations) {
    const body = ["POST", "PUT", "PATCH"].includes(operation.method) ? {} : undefined;
    const attempts = [
      { label: "no token", headers: {} },
      { label: "fake token", headers: { Authorization: "Bearer not-a-token" } },
    ];
    for (const attempt of attempts) {
      const where = `${operationKey(operation)} with ${attempt.label}`;
      const reply = await client.send(operation.method, concretePath(operation.path), {
        headers: attempt.headers,
        ...(body === undefined ? {} : { body }),
      });
      expect(reply.status, where).toBe(401);
      expect(reply.contentType, where).toContain("application/problem+json");
      expect(textField(reply.json, "trace_id"), where).not.toBe("");
      if (operation.schemes.includes("cookieAuth")) {
        expect(textField(reply.json, "code"), where).toBe("UNAUTHENTICATED");
      }
    }
  }
});

test("f10_r03_internal_paths_are_404_from_outside", async () => {
  const user = await pooledUser("first");
  const client = gateway();
  const paths = [
    "/internal/v1/jwks",
    "/internal/v1/sessions/revoked",
    `/internal/v1/users/${randomUUID()}/profile`,
    "/api/v1/../internal/v1/jwks",
    "/api/v1/%2e%2e/internal/v1/jwks",
  ];
  for (const path of paths) {
    for (const [label, jar] of [
      ["with a cookie", user.jar],
      ["without a cookie", new CookieJar()],
    ] as const) {
      const reply = await client.send("GET", path, { jar });
      expect(reply.status, `${path} ${label}`).toBe(404);
      expect(reply.text, `${path} ${label}`).not.toContain("keys");
    }
  }
});

test("f10_r03_sign_out_kills_the_old_cookie_and_refresh", async () => {
  const user = await signIn("out");
  const oldAccess = user.jar.get("ielts_at");
  const oldRefresh = user.jar.get("ielts_rt");
  expect(oldAccess).toBeDefined();
  expect(oldRefresh).toBeDefined();
  const before = await user.client.send("GET", "/api/v1/me", { jar: user.jar });
  expect(before.status).toBe(200);

  const kept = user.jar.clone();
  const out = await user.client.send("POST", "/api/v1/auth/logout", { jar: user.jar });
  expect(out.status).toBe(204);
  expect(user.jar.header()).toBeUndefined();

  await expect
    .poll(async () => (await user.client.send("GET", "/api/v1/me", { jar: kept.clone() })).status, {
      intervals: [250],
      timeout: 10_000,
    })
    .toBe(401);
  const refresh = await user.client.send("POST", "/api/v1/auth/refresh", { jar: kept.clone() });
  expect(refresh.status).toBe(401);
  asRecord(refresh.json, "the refusal");
});
