import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach } from "vitest";

import { resetOfflineDb } from "./src/features/offline/db";
import { resetSync } from "./src/features/offline/sync";
import { setStrictMissingKeys } from "./src/i18n/setup";

beforeEach(() => {
  setStrictMissingKeys(true);
  sessionStorage.clear();
  localStorage.clear();
  resetOfflineDb();
  resetSync();
});

afterEach(() => {
  cleanup();
});
