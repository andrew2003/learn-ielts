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

## Keys
Copy the names from `.env.example` into `~/.config/learn-ielts/secrets.env`, then run `scripts/with_env.sh <command>`.

Books and audio are not part of this repository.
