import { execFile } from "node:child_process";

import { FIXTURE_DIR, audioDirectory } from "./fixture";

const SEED_TIMEOUT_MS = 60_000;
const TEST_ID_LINE = /^test_id=([0-9a-f-]{36})$/m;
const REQUIRED = ["CONTENT_SEED_BIN", "CONTENT_DATABASE_URL", "S3_ENDPOINT", "S3_BUCKET"] as const;

/**
 * Puts the AI-written Listening test in the library of `userId` and answers its id. It never
 * skips: a missing setting is an error that says how to set it.
 */
export async function seedFixtureTest(
  userId: string,
  source: Record<string, string | undefined> = process.env,
): Promise<string> {
  const missing = REQUIRED.filter((name) => (source[name] ?? "") === "");
  if (missing.length > 0) {
    throw new Error(
      `Missing environment variables: ${missing.join(", ")}. ` +
        "Run `python3 scripts/learn.py e2e`, which sets them, or export CONTENT_SEED_BIN " +
        "(target/debug/content-seed, built by `cargo build -p content`) and CONTENT_DATABASE_URL " +
        "(the `content` account of the database of your slot) next to S3_ENDPOINT and S3_BUCKET " +
        "(printed by `python3 infra/local/slot.py env <slot>`).",
    );
  }
  const binary = source["CONTENT_SEED_BIN"] ?? "";
  const args = [
    "--user-id",
    userId,
    "--fixture-dir",
    FIXTURE_DIR,
    "--audio-dir",
    audioDirectory(source),
  ];
  const env = {
    PATH: source["PATH"] ?? "",
    DATABASE_URL: source["CONTENT_DATABASE_URL"] ?? "",
    S3_ENDPOINT: source["S3_ENDPOINT"] ?? "",
    S3_BUCKET: source["S3_BUCKET"] ?? "",
    ...(source["S3_ACCESS_KEY_ID"] === undefined
      ? {}
      : { S3_ACCESS_KEY_ID: source["S3_ACCESS_KEY_ID"] }),
    ...(source["S3_SECRET_ACCESS_KEY"] === undefined
      ? {}
      : { S3_SECRET_ACCESS_KEY: source["S3_SECRET_ACCESS_KEY"] }),
  };
  return new Promise<string>((resolve, reject) => {
    execFile(binary, args, { env, timeout: SEED_TIMEOUT_MS }, (error, stdout, stderr) => {
      if (error !== null) {
        reject(new Error(`content-seed failed: ${stderr.trim() || error.message}`));
        return;
      }
      const id = TEST_ID_LINE.exec(stdout)?.[1];
      if (id === undefined) {
        reject(new Error(`content-seed printed no test id: ${stdout.trim()}`));
        return;
      }
      resolve(id);
    });
  });
}
