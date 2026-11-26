import { expect, test } from "@playwright/test";

import { readEnv } from "../src/env";

test("f10_r03_env_error_names_every_missing_variable", () => {
  let message = "";
  try {
    readEnv({});
  } catch (error) {
    message = error instanceof Error ? error.message : String(error);
  }
  for (const name of ["GATEWAY_URL", "WEB_URL", "MAILPIT_URL"]) {
    expect(message).toContain(name);
  }
});

test("f10_r03_env_reads_the_three_urls_and_names_only_the_missing_one", () => {
  const found = readEnv({
    GATEWAY_URL: "http://127.0.0.1:8280",
    WEB_URL: "http://127.0.0.1:5373",
    MAILPIT_URL: "http://127.0.0.1:19090",
  });
  expect(found).toEqual({
    gatewayUrl: "http://127.0.0.1:8280",
    webUrl: "http://127.0.0.1:5373",
    mailpitUrl: "http://127.0.0.1:19090",
  });
  expect(() => readEnv({ GATEWAY_URL: "http://a", WEB_URL: "http://b" })).toThrow(/MAILPIT_URL/);
  expect(() => readEnv({ GATEWAY_URL: "http://a", WEB_URL: "http://b" })).not.toThrow(/WEB_URL/);
});
