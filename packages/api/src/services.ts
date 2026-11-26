/** Every service that owns an OpenAPI file in `openapi/`. The app only calls the gateway. */
export const API_SERVICES = [
  "gateway",
  "identity",
  "content",
  "practice",
  "learning",
  "ai-media",
] as const;

export type ApiService = (typeof API_SERVICES)[number];
