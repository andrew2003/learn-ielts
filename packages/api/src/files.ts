import { join } from "node:path";
import type { ApiService } from "./services.ts";

const PACKAGE_ROOT = join(import.meta.dirname, "..");

/** Path of the contract file, relative to the repository root. */
export function specRepoPath(service: ApiService): string {
  return `packages/api/openapi/${service}.yaml`;
}

/** Path of the generated types, relative to the repository root. */
export function generatedRepoPath(service: ApiService): string {
  return `packages/api/src/generated/${service}.ts`;
}

export function specFilePath(service: ApiService): string {
  return join(PACKAGE_ROOT, "openapi", `${service}.yaml`);
}

export function generatedFilePath(service: ApiService): string {
  return join(PACKAGE_ROOT, "src", "generated", `${service}.ts`);
}
