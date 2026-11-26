import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export const BUDGET_FILE_VARIABLE = "E2E_BUDGET_FILE";

/** One counter file per run, so a worker restarted after a failure cannot reset the code budget. */
export default function globalSetup(): () => void {
  const folder = mkdtempSync(join(tmpdir(), "learn-ielts-e2e-"));
  process.env[BUDGET_FILE_VARIABLE] = join(folder, "codes-asked");
  return () => {
    rmSync(folder, { recursive: true, force: true });
  };
}
