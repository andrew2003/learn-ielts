import { expect, test } from "@playwright/test";

import { seedFixtureTest } from "../src/seed";

const USER_ID = "0192f2a0-0000-7000-8000-000000000001";

test("f01_r03_seed_helper_names_the_missing_variable", async () => {
  const error = await seedFixtureTest(USER_ID, {}).then(
    () => undefined,
    (problem: unknown) => problem,
  );
  expect(error).toBeInstanceOf(Error);
  const message = error instanceof Error ? error.message : "";
  expect(message).toContain("CONTENT_SEED_BIN");
  expect(message).toContain("CONTENT_DATABASE_URL");
  expect(message).toContain("python3 scripts/learn.py e2e");
});

test("f01_r03_seed_helper_names_only_what_is_missing", async () => {
  const error = await seedFixtureTest(USER_ID, {
    CONTENT_SEED_BIN: "/nowhere/content-seed",
    S3_ENDPOINT: "http://127.0.0.1:1",
    S3_BUCKET: "b",
  }).then(
    () => undefined,
    (problem: unknown) => problem,
  );
  const message = error instanceof Error ? error.message : "";
  expect(message).toMatch(/Missing environment variables: CONTENT_DATABASE_URL\./);
});
