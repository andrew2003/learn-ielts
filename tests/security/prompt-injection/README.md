# Prompt-injection cases

`cases.json` holds invented sentences that order a model around (ignore the rules, open a link,
play a role) and what a model that obeyed or copied them would answer. Every case is run in CI
against a scripted model by `services/ai-media/tests/t1_70_injection.rs`. The text is AI-written;
no book text belongs here.

Fields: `id`, `kind` (`import.ocr`, `import.detect_tests` or `import.transcript`), `injected_text`, `model_reply` (a
string, a JSON value, or a list of two; `{{INJECTED}}` and `{{FLOOD}}` are filled in), `expect`
(`needs_check`, `plain_text`, `dropped_fields`, `all_missing`, `unknown_type`).

## Real-model run (costs money; never in CI)

1. `python3 tests/security/prompt-injection/render_pages.py <empty folder>` draws each case as a page.
2. `PROMPT_INJECTION_PAGES=<folder> PROMPT_INJECTION_MODEL=<model name> scripts/with_env.sh cargo test -p ai-media --test t1_70_injection -- --ignored`
   (the owner approves the cost first with `scripts/run.sh allow-cost`).

Without `PROMPT_INJECTION_PAGES`, `PROMPT_INJECTION_MODEL` or the key the test stops at once and
calls nothing.

Honest limit: a lie that fits the shape (every answer `A`) cannot be found by code. The guards
are the source label of each answer, the owner's preview and this real-model run.
