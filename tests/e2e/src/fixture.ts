import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { AUDIO_DIR_VARIABLE } from "../global-setup";
import { asRecord, listField } from "./json";

export const FIXTURE_DIR = fileURLToPath(
  new URL("../../fixtures/ielts-ai-test-1", import.meta.url),
);
const BUILD_SCRIPT = fileURLToPath(new URL("../../fixtures/build_fixtures.py", import.meta.url));
const FIRST_AUDIO_FILE = "t1_audio1.wav";
const BUILD_TIMEOUT_MS = 60_000;

/** The four WAV files of the sample test, built once per run into the run's own folder. */
export function audioDirectory(source: Record<string, string | undefined> = process.env): string {
  const folder = source[AUDIO_DIR_VARIABLE];
  if (folder === undefined || folder === "") {
    throw new Error(
      `${AUDIO_DIR_VARIABLE} is not set. It is set by the Playwright global setup: run the tests with ` +
        "`python3 scripts/learn.py e2e` or `pnpm --filter @learn-ielts/e2e e2e`.",
    );
  }
  if (!existsSync(join(folder, FIRST_AUDIO_FILE))) {
    mkdirSync(folder, { recursive: true });
    execFileSync("python3", [BUILD_SCRIPT, "--out", folder], {
      stdio: "ignore",
      timeout: BUILD_TIMEOUT_MS,
    });
  }
  return folder;
}

export interface FixtureAnswer {
  number: number;
  raw: string;
  variants: string[];
}

/** The answer key of the sample test, as the AI-written fixture states it. */
export function fixtureAnswers(): Map<number, FixtureAnswer> {
  const file = asRecord(
    JSON.parse(readFileSync(join(FIXTURE_DIR, "answers.json"), "utf8")),
    "answers.json",
  );
  const found = new Map<number, FixtureAnswer>();
  for (const row of listField(file, "answers")) {
    const number = Number(row["number"]);
    const variants = row["variants"];
    found.set(number, {
      number,
      raw: String(row["raw"]),
      variants: Array.isArray(variants) ? variants.map(String) : [],
    });
  }
  return found;
}
