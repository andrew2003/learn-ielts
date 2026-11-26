# Learn IELTS

Study and practice app for IELTS Academic on computer: mock tests, vocabulary, grammar, Writing and Speaking feedback.

Work in progress.

## Stack
React and TypeScript (web, Tauri, Capacitor) · Rust services · PostgreSQL · NATS

## Layout
| Folder | Content |
|---|---|
| `apps/` | Web and admin clients |
| `packages/` | Shared UI and API client |
| `services/`, `crates/` | Rust services and shared crates |
| `infra/` | Local and Kubernetes setup |
| `tests/` | Fixtures and end-to-end tests |

## Commands
Everything goes through one script that uses only Python 3: `python3 scripts/learn.py <command>`.

| Command | What it does |
|---|---|
| `dev` | Starts the local stack, builds and starts the five Rust services and the web app, waits until they answer, and stops them all on Ctrl+C. |
| `stop` | Stops the stack of your slot. Data is kept. |
| `status` | Shows what is up on your slot. |
| `env` | Prints the variables and URLs of your slot. |
| `check [rust\|web\|scripts\|infra]` | Runs every check step (all steps run even when one fails), prints the real exit codes and a summary, and exits non-zero when any step failed. |
| `seed` | Checks the test accounts in `tests/fixtures/seed-users.json`. Nothing is stored yet; the identity service will add that step. |
| `hooks` | Installs the `pre-push` hook (see "Checks"). |
| `backup-keygen` | Creates the backup encryption file once. Copy it to two places. |
| `backup` | Writes an encrypted copy of Postgres and the stored files to another drive. |
| `backup verify ARCHIVE` | Restores into a temporary database, compares row counts, then drops that database again. |
| `restore ARCHIVE` | Restores into a new temporary database (never the live one) and prints the row counts. |
| `backup-schedule-hint` | Prints a daily timer you can copy. Nothing is installed for you. |

Example: `LEARN_IELTS_SLOT=2 python3 scripts/learn.py dev`

**Slot.** `LEARN_IELTS_SLOT` (default `0`) picks your own stack. `dev` and `seed` accept 0 to 7; slots 8 and 9 belong to the Docker tests. Service ports are the usual ones plus 100 times the slot (slot 2: gateway 8280, web 5373). The infrastructure ports are in `infra/local/README.md`.

**check.** `rust`: format, clippy, tests (starts the stack of your slot and passes `TEST_DATABASE_URL` and `NATS_URL`). `web`: format, lint, type check, tests. `scripts`: the Python tests. `infra`: the Docker tests, under the shared lock. The `scripts` and `infra` steps run without the variable `LEARN_IELTS_AUTO`, because a test of the repository guard fails when it is set.

**Backup.** `LEARN_IELTS_BACKUP_DIR` (or `--dest`) must be an existing folder on another drive. `LEARN_IELTS_BACKUP_KEY_FILE` (default `~/.config/learn-ielts/backup.key`) points to the file made by `backup-keygen`. Archives are encrypted with `gpg`, are never overwritten, and the script never deletes anything on the drive.

## Checks
Every pull request runs five GitHub Actions jobs (`.github/workflows/ci.yml`):

| Job | What it checks |
|---|---|
| `guard` | `python3 scripts/repo_guard.py all`: no book, audio or key in Git (by name or by file content), no local-only file, no Vietnamese text outside `locales/`, `content/` and the docs folders, merged migrations never edited |
| `rust` | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` with a Postgres and a NATS started for the run |
| `web` | `pnpm format:check`, `lint`, `typecheck`, `test`, `build` |
| `scripts` | The Python script tests and the Docker-free local stack tests |
| `ci` | Passes only when the four jobs above passed; the one name to require on `main` |

Run the guard yourself with `python3 scripts/repo_guard.py all` (add `--base origin/main` to check migrations). It prints the rule, the file and the line, never the text it found.

Install the `pre-push` hook once with `python3 scripts/install_hooks.py` (or `python3 scripts/learn.py hooks`). It stops a push to `main`, a forced push, and a push that needs a fetch first. Books and audio never go to Git, not even as test data.

## Keys
Copy the names from `.env.example` into `~/.config/learn-ielts/secrets.env`, then run `scripts/with_env.sh <command>`.

Books and audio are not part of this repository.
