import { defineConfig } from "@playwright/test";

const SECOND = 1000;
const TEST_TIMEOUT_MS = 60 * SECOND;
const DESKTOP_VIEWPORT = { width: 1440, height: 900 };

export default defineConfig({
  globalSetup: "./global-setup.ts",
  workers: 1,
  fullyParallel: false,
  retries: 0,
  timeout: TEST_TIMEOUT_MS,
  expect: { timeout: 10 * SECOND },
  outputDir: "test-results",
  reporter: process.env["CI"]
    ? [["list"], ["html", { open: "never", outputFolder: "playwright-report" }]]
    : [["list"]],
  projects: [
    { name: "offline", testDir: "./offline", testMatch: "*.spec.ts" },
    { name: "api", testDir: "./api", testMatch: "*.spec.ts" },
    {
      name: "browser",
      testDir: "./browser",
      testMatch: "*.spec.ts",
      use: {
        channel: "chrome",
        headless: true,
        viewport: DESKTOP_VIEWPORT,
        baseURL: process.env["WEB_URL"],
      },
    },
  ],
});
