"""Loads the grammar lessons of `content/grammar` into a slot and publishes the checked ones."""

from __future__ import annotations

import re
import subprocess
from pathlib import Path

import learn_backup
from learn_slot import slot

COMMANDS = ("lessons",)
DEFAULT_BATCH = "slice-4"
STATUS_LINE = re.compile(r"(GR-\d-\d{2}) v(\d+) (draft|checked|published|retired) ")
RUN_TIMEOUT_SECONDS = 300


def parse(argv: list[str], deps: learn_backup.BackupDeps) -> tuple[int, str]:
    parser = learn_backup.Parser(prog="learn.py lessons", add_help=False, allow_abbrev=False)
    parser.add_argument("--slot")
    parser.add_argument("--batch", default=DEFAULT_BATCH)
    args = parser.parse_args(argv)
    return learn_backup.slot_number(deps, args.slot), args.batch


def require_database(deps: learn_backup.BackupDeps, number: int) -> None:
    try:
        learn_backup.psql(deps, number, slot.names(number)["database"], "SELECT 1")
    except slot.Failure:
        # The database's own message is dropped: it helps nobody who only needs to start the stack.
        raise slot.Failure(
            f"Cannot reach the database of slot {number}: start the stack with `python3 scripts/learn.py dev`, "
            "then try again."
        ) from None


def run_program(runner, command: list[str], env: dict[str, str], what: str) -> str:
    """The program's output. Its lines hold only counts, codes and checker problems."""
    try:
        done = runner(command, RUN_TIMEOUT_SECONDS, env=env)
    except FileNotFoundError:
        raise slot.Failure(
            "The lesson program is not built yet: run `python3 scripts/learn.py dev` once, then try again."
        ) from None
    except subprocess.TimeoutExpired:
        raise slot.Failure(f"{what} took longer than {RUN_TIMEOUT_SECONDS} s and was stopped.") from None
    if done.returncode != 0:
        raise slot.Failure(f"{what} failed.\n{done.stdout}{done.stderr}".rstrip())
    return done.stdout


def latest_states(status: str) -> dict[str, str]:
    """The state of the highest version of each topic."""
    latest: dict[str, tuple[int, str]] = {}
    for line in status.splitlines():
        found = STATUS_LINE.match(line)
        if found is None:
            continue
        code, version, state = found.group(1), int(found.group(2)), found.group(3)
        if code not in latest or version > latest[code][0]:
            latest[code] = (version, state)
    return {code: state for code, (_, state) in latest.items()}


def release(
    deps: learn_backup.BackupDeps,
    number: int,
    runner,
    binary: Path,
    env: dict[str, str],
    content: Path,
    batch: str,
) -> None:
    require_database(deps, number)
    run_program(runner, [str(binary), "load", str(content)], env, "Loading the lessons")
    states = latest_states(run_program(runner, [str(binary), "status"], env, "Listing the lessons"))
    checked = [code for code, state in states.items() if state == "checked"]
    if checked:
        # Publishing a topic that is already published is refused, so only these are named.
        run_program(runner, [str(binary), "publish", "--batch", batch, *checked], env, "Publishing the lessons")
    found = list(states.values())
    print(
        f"Grammar lessons of slot {number}: published now: {len(checked)}; "
        f"already published: {found.count('published')}; still draft: {found.count('draft')}.",
        file=deps.out,
    )
