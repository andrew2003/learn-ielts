import { expect, test } from "@playwright/test";

import { CookieJar } from "../src/cookies";

test("f10_r03_cookie_jar_stores_http_only_cookies_and_drops_cleared_ones", () => {
  const jar = new CookieJar();
  expect(jar.header()).toBeUndefined();
  jar.store(["ielts_at=x; Path=/; HttpOnly; Secure; Max-Age=600"]);
  expect(jar.header()).toBe("ielts_at=x");
  jar.store(["ielts_rt=y; Path=/api/v1/auth; HttpOnly; Secure; Max-Age=2592000"]);
  expect(jar.header()).toBe("ielts_at=x; ielts_rt=y");
  expect(jar.get("ielts_rt")).toBe("y");
  jar.store(["ielts_at=; Path=/; HttpOnly; Secure; Max-Age=0"]);
  expect(jar.header()).toBe("ielts_rt=y");
  expect(jar.get("ielts_at")).toBeUndefined();
  jar.store(["ielts_rt=gone; Expires=Thu, 01 Jan 1970 00:00:00 GMT"]);
  expect(jar.header()).toBeUndefined();
});

test("f10_r03_cookie_jar_replaces_a_value_and_keeps_a_snapshot_apart", () => {
  const jar = new CookieJar();
  jar.store(["ielts_at=one; Max-Age=600"]);
  const copy = jar.clone();
  jar.store(["ielts_at=two; Max-Age=600"]);
  expect(jar.get("ielts_at")).toBe("two");
  expect(copy.get("ielts_at")).toBe("one");
});
