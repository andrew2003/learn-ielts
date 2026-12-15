import createClient from "openapi-fetch";
import type { paths as GatewayPaths } from "./generated/gateway.ts";
import type { paths as IdentityPaths } from "./generated/identity.ts";
import type { paths as ContentPaths } from "./generated/content.ts";
import type { paths as PracticePaths } from "./generated/practice.ts";
import type { paths as LearningPaths } from "./generated/learning.ts";
import type { paths as AiMediaPaths } from "./generated/ai-media.ts";

export type { paths as GatewayPaths } from "./generated/gateway.ts";
export type { paths as IdentityPaths } from "./generated/identity.ts";
export type { components as IdentityComponents } from "./generated/identity.ts";
export type { paths as ContentPaths } from "./generated/content.ts";
export type { components as ContentComponents } from "./generated/content.ts";
export type { paths as PracticePaths } from "./generated/practice.ts";
export type { components as PracticeComponents } from "./generated/practice.ts";
export type { paths as LearningPaths } from "./generated/learning.ts";
export type { components as LearningComponents } from "./generated/learning.ts";
export type { paths as AiMediaPaths } from "./generated/ai-media.ts";
export type { components as AiMediaComponents } from "./generated/ai-media.ts";

type PublicIdentityPaths = {
  [
    K in keyof IdentityPaths as K extends `/internal/${string}` ? never : Exclude<K, "/health">
  ]: IdentityPaths[K];
};

type PublicContentPaths = {
  [
    K in keyof ContentPaths as K extends `/internal/${string}` ? never : Exclude<K, "/health">
  ]: ContentPaths[K];
};

type PublicPracticePaths = {
  [
    K in keyof PracticePaths as K extends `/internal/${string}` ? never : Exclude<K, "/health">
  ]: PracticePaths[K];
};

type PublicLearningPaths = {
  [
    K in keyof LearningPaths as K extends `/internal/${string}` ? never : Exclude<K, "/health">
  ]: LearningPaths[K];
};

type PublicAiMediaPaths = {
  [
    K in keyof AiMediaPaths as K extends `/internal/${string}` ? never : Exclude<K, "/health">
  ]: AiMediaPaths[K];
};

export type AppPaths = GatewayPaths &
  PublicIdentityPaths &
  PublicContentPaths &
  PublicPracticePaths &
  PublicLearningPaths &
  PublicAiMediaPaths;

/** The app only talks to the gateway; it forwards to the right service. */
export function createGatewayClient(baseUrl: string, options: { fetch?: typeof fetch } = {}) {
  return options.fetch === undefined
    ? createClient<AppPaths>({ baseUrl })
    : createClient<AppPaths>({ baseUrl, fetch: options.fetch });
}
