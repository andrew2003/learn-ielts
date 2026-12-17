"""Loads the small sample dictionary into the sources of a slot that have no import yet."""

from __future__ import annotations

import subprocess
from pathlib import Path

import learn_backup
from learn_slot import slot

COMMANDS = ("samples",)
# In import order; each file is in `tests/fixtures/dictionary/`.
SOURCES = {
    "enwiktionary": "enwiktionary.jsonl",
    "viwiktionary": "viwiktionary.jsonl",
    "cmudict": "cmudict.dict",
    "cefr-j": "cefr-j.csv",
    "octanove": "octanove.csv",
}
IMPORTED_SQL = "SELECT source FROM learning.dictionary_sources"
RUN_TIMEOUT_SECONDS = 120


def slot_of(argv: list[str], deps: learn_backup.BackupDeps) -> int:
    parser = learn_backup.Parser(prog="learn.py samples", add_help=False, allow_abbrev=False)
    parser.add_argument("--slot")
    return learn_backup.slot_number(deps, parser.parse_args(argv).slot)


def imported_sources(deps: learn_backup.BackupDeps, number: int) -> set[str]:
    try:
        done = learn_backup.psql(deps, number, slot.names(number)["database"], IMPORTED_SQL)
    except slot.Failure:
        # The database's own message is dropped: it helps nobody who only needs to start the stack.
        raise slot.Failure(
            f"Cannot read the dictionary of slot {number}: start the stack with `python3 scripts/learn.py dev`, "
            "then try again."
        ) from None
    return set(done.stdout.split())


def run_binary(runner, command: list[str], env: dict[str, str], what: str) -> None:
    try:
        done = runner(command, RUN_TIMEOUT_SECONDS, env=env)
    except FileNotFoundError:
        raise slot.Failure(
            "The dictionary program is not built yet: run `python3 scripts/learn.py dev` once, then try again."
        ) from None
    except subprocess.TimeoutExpired:
        raise slot.Failure(f"{what} took longer than {RUN_TIMEOUT_SECONDS} s and was stopped.") from None
    if done.returncode != 0:
        raise slot.Failure(f"{what} failed.")


def load(
    deps: learn_backup.BackupDeps, number: int, runner, binary: Path, env: dict[str, str], fixtures: Path
) -> None:
    """A source that has an import is never touched: an import replaces everything of its source."""
    listed = imported_sources(deps, number)
    missing = [source for source in SOURCES if source not in listed]
    for source in missing:
        command = [str(binary), "import", "--source", source, str(fixtures / SOURCES[source])]
        run_binary(runner, command, env, f"The import of {source}")
    run_binary(runner, [str(binary), "decks"], env, "Building the word lists")
    kept = [source for source in SOURCES if source in listed]
    print(
        f"Sample dictionary of slot {number}: loaded: {', '.join(missing) or 'none'}; "
        f"kept: {', '.join(kept) or 'none'}.",
        file=deps.out,
    )
