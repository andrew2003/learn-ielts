import { expect, test, vi } from "vitest";

import { FakeGateway, makeDevice } from "../test/fake-gateway";
import { createApiClient } from "./client";
import { ApiError, NetworkError } from "./errors";
import { safeNext } from "./safe-next";
import { uuidv7 } from "./uuid";

function clientFor(gateway: FakeGateway, onSessionLost = vi.fn()) {
  const api = createApiClient({
    fetch: gateway.fetch,
    baseUrl: "http://gateway.test",
    appVersion: "9.9.9",
    onSessionLost,
  });
  return { api, onSessionLost };
}

test("f10_r03_safe_next_rejects_open_redirects", () => {
  for (const bad of [
    "//evil.test",
    "/\\evil",
    "https://evil.test",
    "javascript:alert(1)",
    "/a//b",
    "/a\u0000b",
    "",
    null,
    undefined,
    "evil",
  ]) {
    expect(safeNext(bad), String(bad)).toBe("/");
  }
  expect(safeNext("/account/devices?x=1")).toBe("/account/devices?x=1");
  expect(safeNext("/")).toBe("/");
});

test("t1_21_uuidv7_has_version_variant_and_time_order", () => {
  const a = uuidv7(1_000_000_000_000);
  const b = uuidv7(1_000_000_000_001);
  expect(a).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  expect(a < b).toBe(true);
  expect(uuidv7()).not.toBe(uuidv7());
});

test("t1_21_every_call_carries_the_web_headers_and_writes_carry_a_key", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  const { api } = clientFor(gateway);
  await api.getMe();
  await api.logout(uuidv7());
  const [read, write] = gateway.calls;
  expect(read?.headers.get("X-Requested-With")).toBe("ielts-web");
  expect(read?.headers.get("X-App-Version")).toBe("9.9.9");
  expect(write?.key).not.toBeNull();
});

test("t1_21_errors_become_api_error_and_network_error", async () => {
  const gateway = new FakeGateway();
  gateway.script("POST /api/v1/auth/otp", {
    status: 429,
    code: "OTP_RATE_LIMITED",
    retryAfter: 30,
    traceId: "t-1",
  });
  const { api } = clientFor(gateway);
  const error = await api.requestOtp("a@b.test", "en", uuidv7()).catch((e: unknown) => e);
  expect(error).toBeInstanceOf(ApiError);
  expect(error).toMatchObject({
    status: 429,
    code: "OTP_RATE_LIMITED",
    retryAfterSeconds: 30,
    traceId: "t-1",
  });

  gateway.script("POST /api/v1/auth/otp", "network");
  await expect(api.requestOtp("a@b.test", "en", uuidv7())).rejects.toBeInstanceOf(NetworkError);
});

test("f10_r03_expired_access_refreshes_once_for_parallel_calls", async () => {
  const gateway = new FakeGateway({ signedIn: true, devices: [makeDevice(1, { current: true })] });
  const { api, onSessionLost } = clientFor(gateway);
  gateway.expireAccess();

  const keys = [uuidv7(), uuidv7()];
  const results = await Promise.all([
    api.getMe(),
    api.listDevices(null),
    api.revokeDevice(makeDevice(9).id, keys[0] ?? "").catch((e: unknown) => e),
  ]);
  expect(results[0]).toMatchObject({ email: "me@example.test" });
  expect(results[2]).toMatchObject({ status: 404 });
  expect(gateway.count("POST /api/v1/auth/refresh")).toBe(1);
  expect(gateway.count("GET /api/v1/me")).toBe(2);
  expect(gateway.count("GET /api/v1/me/devices")).toBe(2);
  const deletes = gateway.calls.filter((call) => call.method === "DELETE");
  expect(deletes).toHaveLength(2);
  expect(new Set(deletes.map((call) => call.key))).toEqual(new Set([keys[0]]));
  expect(onSessionLost).not.toHaveBeenCalled();
});

test("f10_r03_failed_refresh_loses_the_session", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  const { api, onSessionLost } = clientFor(gateway);
  gateway.expireAccess();
  gateway.refreshValid = false;
  await expect(api.getMe()).rejects.toMatchObject({ status: 401 });
  expect(onSessionLost).toHaveBeenCalledTimes(1);
  expect(gateway.count("POST /api/v1/auth/refresh")).toBe(1);
});

test("f10_r03_sign_in_calls_never_trigger_a_refresh", async () => {
  const gateway = new FakeGateway();
  gateway.script("POST /api/v1/auth/otp/verify", { status: 401, code: "UNAUTHENTICATED" });
  const { api } = clientFor(gateway);
  const device = { name: "x", platform: "web", app_version: "1" };
  await expect(
    api.verifyOtp(
      { challengeId: "0192f3c0-0000-7000-8000-00000000c001", code: "123456", device },
      uuidv7(),
    ),
  ).rejects.toBeInstanceOf(ApiError);
  expect(gateway.count("POST /api/v1/auth/refresh")).toBe(0);
});

test("t1_21_fake_gateway_matches_the_contract", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  const bare = await gateway.fetch("http://gateway.test/api/v1/auth/logout", { method: "POST" });
  expect(bare.status).toBe(400);
  const noKey = await gateway.fetch("http://gateway.test/api/v1/auth/logout", {
    method: "POST",
    headers: { "X-Requested-With": "ielts-web" },
  });
  expect(noKey.status).toBe(400);
  const ok = await gateway.fetch("http://gateway.test/api/v1/auth/logout", {
    method: "POST",
    headers: { "X-Requested-With": "ielts-web", "Idempotency-Key": uuidv7() },
  });
  expect(ok.status).toBe(204);
  expect(gateway.keys).toHaveLength(1);
});
