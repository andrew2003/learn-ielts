import createClient from "openapi-fetch";
import type { paths as GatewayPaths } from "./generated/gateway.ts";

export type { paths as GatewayPaths } from "./generated/gateway.ts";
export type { paths as IdentityPaths } from "./generated/identity.ts";
export type { paths as ContentPaths } from "./generated/content.ts";
export type { paths as PracticePaths } from "./generated/practice.ts";
export type { paths as LearningPaths } from "./generated/learning.ts";
export type { paths as AiMediaPaths } from "./generated/ai-media.ts";

/** The app only talks to the gateway; it forwards to the right service. */
export function createGatewayClient(baseUrl: string) {
  return createClient<GatewayPaths>({ baseUrl });
}
