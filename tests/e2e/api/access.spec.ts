import { randomBytes, randomUUID } from "node:crypto";

import { expect, test } from "@playwright/test";

import { asRecord, listField, textField } from "../src/json";
import { pooledUser } from "../src/users";
import type { SignedInUser } from "../src/users";

let userA: SignedInUser;
let userB: SignedInUser;
let deviceOfB: string;

async function devicesOf(user: SignedInUser): Promise<Record<string, unknown>[]> {
  const reply = await user.client.send("GET", "/api/v1/me/devices", { jar: user.jar });
  expect(reply.status).toBe(200);
  return listField(reply.json, "items");
}

async function meOf(user: SignedInUser): Promise<Record<string, unknown>> {
  const reply = await user.client.send("GET", "/api/v1/me", { jar: user.jar });
  expect(reply.status).toBe(200);
  return asRecord(reply.json, "the profile");
}

test.beforeAll(async () => {
  userA = await pooledUser("first");
  userB = await pooledUser("second");
  const [first] = await devicesOf(userB);
  deviceOfB = textField(first, "id");
});

test("f10_r03_a_deleting_b_device_gets_404_and_b_is_untouched", async () => {
  const reply = await userA.client.send("DELETE", `/api/v1/me/devices/${deviceOfB}`, {
    jar: userA.jar,
  });
  expect(reply.status).toBe(404);
  expect(reply.contentType).toContain("application/problem+json");
  expect(textField(reply.json, "code")).toBe("NOT_FOUND");
  expect(textField(reply.json, "trace_id")).not.toBe("");

  const devices = await devicesOf(userB);
  const survivor = devices.find((device) => device["id"] === deviceOfB);
  expect(survivor?.["current"]).toBe(true);
  expect(textField(await meOf(userB), "email")).toBe(userB.email);
});

test("f10_r03_unknown_device_and_b_device_answer_alike", async () => {
  const ofB = await userA.client.send("DELETE", `/api/v1/me/devices/${deviceOfB}`, {
    jar: userA.jar,
  });
  const unknown = await userA.client.send("DELETE", `/api/v1/me/devices/${randomUUID()}`, {
    jar: userA.jar,
  });
  expect(ofB.status).not.toBe(403);
  expect(unknown.status).not.toBe(403);
  expect(ofB.status).toBe(404);
  expect(unknown.status).toBe(404);
  for (const field of ["status", "type", "title", "code"]) {
    expect(asRecord(ofB.json, "answer")[field], field).toEqual(
      asRecord(unknown.json, "answer")[field],
    );
  }
});

test("f10_r03_each_user_lists_only_own_devices_and_profile", async () => {
  const idsOfA = (await devicesOf(userA)).map((device) => device["id"]);
  expect(idsOfA).toContain(userA.deviceId);
  expect(idsOfA).not.toContain(deviceOfB);
  const profileA = await meOf(userA);
  expect(profileA["email"]).toBe(userA.email);
  expect(profileA["id"]).toBe(userA.userId);
  expect(profileA["id"]).not.toBe(userB.userId);
});

test("f10_r03_user_id_in_body_or_header_is_ignored", async () => {
  const before = await meOf(userB);
  // identity refuses any body field that is not display_name, tz or locale (422 UNKNOWN_FIELD).
  const patch = await userA.client.send("PATCH", "/api/v1/me", {
    jar: userA.jar,
    body: {
      display_name: "Not allowed",
      id: userB.userId,
      user_id: userB.userId,
      email: userB.email,
    },
  });
  expect(patch.status).toBe(422);
  expect(patch.status).toBeLessThan(500);
  expect(await meOf(userB)).toEqual(before);
  expect((await meOf(userA))["id"]).toBe(userA.userId);

  const forged = await userA.client.send("GET", "/api/v1/me", {
    jar: userA.jar,
    headers: {
      "X-User-Id": userB.userId,
      "X-User-Roles": "admin",
      "X-Internal-Auth": "forged.internal.token",
    },
  });
  expect(forged.status).toBe(200);
  const profile = asRecord(forged.json, "the profile");
  expect(profile["id"]).toBe(userA.userId);
  expect(profile["email"]).toBe(userA.email);
  expect(profile["roles"]).not.toContain("admin");
});

test("f10_r03_same_idempotency_key_never_replays_across_users", async () => {
  const key = randomUUID();
  const nameOfB = `Bee ${randomBytes(3).toString("hex")}`;
  const nameOfA = `Aye ${randomBytes(3).toString("hex")}`;
  const first = await userB.client.send("PATCH", "/api/v1/me", {
    jar: userB.jar,
    idempotencyKey: key,
    body: { display_name: nameOfB },
  });
  expect(first.status).toBe(200);
  const second = await userA.client.send("PATCH", "/api/v1/me", {
    jar: userA.jar,
    idempotencyKey: key,
    body: { display_name: nameOfA },
  });
  expect(second.status).toBe(200);
  expect(second.headers["idempotent-replayed"]).toBeUndefined();
  const answer = asRecord(second.json, "the profile");
  expect(answer["id"]).toBe(userA.userId);
  expect(answer["display_name"]).toBe(nameOfA);
  expect((await meOf(userB))["display_name"]).toBe(nameOfB);
});
