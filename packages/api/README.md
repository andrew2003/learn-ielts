# @learn-ielts/api

API contracts and the TypeScript client generated from them.

## Order of work

1. Edit the contract: `openapi/<service>.yaml` is the source of truth.
2. Run `pnpm api:generate` from the repository root. It rewrites `src/generated/<service>.ts`.
3. Commit the contract and the generated files on their own, before any code that uses them.
4. Then write the service code and the app code.

## Rules

- Never edit `src/generated/` by hand. Prettier and ESLint skip it on purpose.
- The app only calls the gateway: `createGatewayClient(baseUrl)`. Its paths (`AppPaths`) are the gateway's own routes plus the public identity, content and practice routes; `/internal/v1/**` is not callable.
- House rules are tested in `src/house-rules.ts`: paths start with `/api/v1/`, `/api/v1/admin/` or
  `/internal/v1/` (only `/health` and `/ready` are exempt); every write references `IdempotencyKey` (except `POST /api/v1/attempts/{attempt_id}/heartbeat` and `.../events`, which repeat by design); every `4xx`
  and `5xx` response is `application/problem+json`; path parameters named `*_id` are `format: uuid`;
  `operationId` values are camelCase and unique across all files; every property named `*_ms` is an integer with a
  minimum of 0 (`ms-integer`).
- Audio times are whole milliseconds named `*_ms`. Marks count on the source timeline (the original audio, before
  any cut or silence); playing uses the part's `PlaybackPlan`, which converts a source mark to the time the learner hears.

## When the generated client is stale

`pnpm test` generates every file in memory and compares it with the committed one. A stale file
fails with the name of the file and the line `Run pnpm api:generate`.
