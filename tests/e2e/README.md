# End-to-end tests

Real stack (Postgres, NATS, Mailpit, gateway, identity, web), real sign-ins, real Chrome.

- `python3 scripts/learn.py e2e [playwright args]` starts the stack of your slot, runs the `api` and `browser` projects, and stops the stack. Before the tests it loads the small sample dictionary of `tests/fixtures/dictionary` into the sources of the slot that have no import yet, so a real dictionary is never replaced, and publishes the grammar lessons of `content/grammar` (what `python3 scripts/learn.py lessons` does). Chrome comes from the machine (`channel: "chrome"`); nothing is downloaded.
- `pnpm --filter @learn-ielts/e2e test` runs only the `offline` project: no stack, no Chrome. It is part of `pnpm test`.
- With a stack that is already running: run `python3 scripts/learn.py samples` and `python3 scripts/learn.py lessons` once, export `GATEWAY_URL`, `WEB_URL`, `MAILPIT_URL` (printed by `python3 scripts/learn.py env`), then `pnpm --filter @learn-ielts/e2e e2e`. The exam scenarios also need `CONTENT_SEED_BIN` (the `target/debug/content-seed` file that `cargo build -p content` makes), `CONTENT_DATABASE_URL` (`postgres://content:content_dev@<host>:<port>/<database>` of your slot) and the slot's `S3_ENDPOINT` and `S3_BUCKET` (`python3 infra/local/slot.py env <slot>`). `python3 scripts/learn.py e2e` sets all of them.

Each scenario signs in its own users (`e2e-<label>-<8 hex>@example.test`). One run may ask for at most 20 codes (`CODE_BUDGET` in `src/users.ts`; the gateway allows 20 per hour per address of the caller), so reuse a signed-in user when you can. Specs that only need some signed-in account take `pooledUser("first")` or `pooledUser("second")`; never sign such a user out. A fresh gateway starts with every `learn.py e2e` run, so the budget is per run.

Adding access rows: a new operation with an id in its path in any `packages/api/openapi/*.yaml` needs a row in `src/access/matrix.ts` (`test`: the title of the test in `api/` that proves user A gets `404` on user B's id, or `deferred: "<task code>"` while the service is not live), or `pnpm test` goes red. Every secured operation of the contract is also checked for `401` without a token and with a fake one; that needs no row.

The exam scenarios (`browser/full-flow.spec.ts`, `browser/connection.spec.ts`) do not import a test from pages: the AI-written Listening test of `tests/fixtures/ielts-ai-test-1` is put into the signed-in user's library by `content-seed` (a dev-only command of the `content` service; it refuses a database or file store that is not on this machine). The audio is built once per run by `tests/fixtures/build_fixtures.py` into a folder that the global setup removes at the end. The import from pages is tested in Rust (`services/ai-media/tests/t1_42_flow.rs`).

`browser/slice-2.spec.ts` sits an exam, diagnoses five mistakes, checks the error book, and prints the report of `python3 scripts/learn.py suggestions` for its own user.

Texts the pages show are read from the web's own `en.json` files (`src/ui-text.ts`); locators use role, label and text, never CSS classes. No test sleeps: waits poll with a deadline.

`browser/slice-3.spec.ts` adds words in the five ways, sends reviews dated three, one and zero study days back through `syncReviews` (the server clock is not touched), checks the day every card comes back and today's queue, rates one card on screen and plays one game by keyboard.

`browser/slice-4.spec.ts` takes one new learner from the first sign-in to the end of the day (a word review, a grammar lesson and a guided listening lesson), plays both grammar games and reads the settings on a second device. `api/grammar-access.spec.ts` checks that another learner cannot reach those records.
