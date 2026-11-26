# End-to-end tests

Real stack (Postgres, NATS, Mailpit, gateway, identity, web), real sign-ins, real Chrome.

- `python3 scripts/learn.py e2e [playwright args]` starts the stack of your slot, runs the `api` and `browser` projects, and stops the stack. Chrome comes from the machine (`channel: "chrome"`); nothing is downloaded.
- `pnpm --filter @learn-ielts/e2e test` runs only the `offline` project: no stack, no Chrome. It is part of `pnpm test`.
- With a stack that is already running: export `GATEWAY_URL`, `WEB_URL`, `MAILPIT_URL` (printed by `python3 scripts/learn.py env`), then `pnpm --filter @learn-ielts/e2e e2e`.

Each scenario signs in its own users (`e2e-<label>-<8 hex>@example.test`). One run may ask for at most 12 codes (`CODE_BUDGET` in `src/users.ts`; the gateway allows 20 per hour per address of the caller), so reuse a signed-in user when you can. A fresh gateway starts with every `learn.py e2e` run, so the budget is per run.

Adding access rows: a new operation with an id in its path in any `packages/api/openapi/*.yaml` needs a row in `src/access/matrix.ts` (`test`: the title of the test in `api/` that proves user A gets `404` on user B's id, or `deferred: "<task code>"` while the service is not live), or `pnpm test` goes red. Every secured operation of the contract is also checked for `401` without a token and with a fake one; that needs no row.

Texts the pages show are read from the web's own `en.json` files (`src/ui-text.ts`); locators use role, label and text, never CSS classes. No test sleeps: waits poll with a deadline.
