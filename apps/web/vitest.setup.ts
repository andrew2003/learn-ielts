import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach } from "vitest";

import { setStrictMissingKeys } from "./src/i18n/setup";

beforeEach(() => {
  setStrictMissingKeys(true);
  sessionStorage.clear();
  localStorage.clear();
});

afterEach(() => {
  cleanup();
});
