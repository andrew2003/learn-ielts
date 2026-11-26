import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { parse } from "yaml";

import { asRecord } from "../json";

export const CONTRACT_FOLDER = join(
  dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
  "..",
  "..",
  "packages",
  "api",
  "openapi",
);

const METHODS = ["get", "put", "post", "delete", "patch"] as const;
const API_PREFIX = "/api/v1/";
const PATH_PARAMETER = /\{([^}]+)\}/g;

export interface Operation {
  method: string;
  path: string;
  file: string;
  idParameters: string[];
  schemes: string[];
  secured: boolean;
}

export const operationKey = (operation: Pick<Operation, "method" | "path">): string =>
  `${operation.method} ${operation.path}`;

function schemesOf(security: unknown): string[] {
  if (!Array.isArray(security)) {
    return [];
  }
  return security.flatMap((requirement) => Object.keys(asRecord(requirement, "a security entry")));
}

/** Every operation under `/api/v1` of every `*.yaml` in the folder (`/internal`, `/health`, `/ready` are never listed). */
export function readContract(folder: string = CONTRACT_FOLDER): Operation[] {
  const found: Operation[] = [];
  for (const file of readdirSync(folder)
    .filter((name) => name.endsWith(".yaml"))
    .sort()) {
    const document = asRecord(parse(readFileSync(join(folder, file), "utf8")), file);
    const paths = asRecord(document["paths"] ?? {}, `paths of ${file}`);
    for (const [path, item] of Object.entries(paths)) {
      if (!path.startsWith(API_PREFIX)) {
        continue;
      }
      const methods = asRecord(item, path);
      for (const method of METHODS) {
        const operation = methods[method];
        if (operation === undefined) {
          continue;
        }
        const body = asRecord(operation, `${method} ${path}`);
        const schemes = schemesOf(body["security"] ?? document["security"]);
        found.push({
          method: method.toUpperCase(),
          path,
          file,
          idParameters: [...path.matchAll(PATH_PARAMETER)].map((match) => match[1] ?? ""),
          schemes,
          secured: schemes.length > 0,
        });
      }
    }
  }
  return found;
}

export const privateOperations = (operations: Operation[]): Operation[] =>
  operations.filter((operation) => operation.secured);

export const operationsWithAnId = (operations: Operation[]): Operation[] =>
  operations.filter((operation) => operation.idParameters.length > 0);
