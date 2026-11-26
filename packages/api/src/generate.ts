import openapiTS, { astToString, type OpenAPI3 } from "openapi-typescript";
import { parse } from "yaml";
import { generatedRepoPath, specRepoPath } from "./files.ts";
import type { ApiService } from "./services.ts";

const HEADER = `/**
 * Generated from the OpenAPI contract by \`pnpm api:generate\`.
 * Do not edit by hand: change the YAML file and generate again.
 */

`;

/** TypeScript types for one contract file, exactly as they must be committed. */
export async function generateTypes(yamlText: string): Promise<string> {
  const document = parse(yamlText) as OpenAPI3;
  const ast = await openapiTS(document);
  return HEADER + astToString(ast);
}

/** `null` when the committed file matches fresh output, otherwise a message that says what to run. */
export function describeDrift(
  service: ApiService,
  committed: string,
  fresh: string,
): string | null {
  if (committed === fresh) {
    return null;
  }
  return `${generatedRepoPath(service)} no longer matches ${specRepoPath(service)}. Run \`pnpm api:generate\` and commit the result.`;
}
