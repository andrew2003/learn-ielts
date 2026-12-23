"""Puts the AI-written Listening test of the repository into one local account."""

from __future__ import annotations

import re
import subprocess
import sys
import tempfile
from pathlib import Path

import learn_backup
from learn_slot import slot

COMMANDS = ("sample-test",)
# Fixed text: the address the caller types is compared here, never put into the query.
USERS_SQL = "SELECT id, email FROM identity.users"
RUN_TIMEOUT_SECONDS = 120
NOT_BUILT = "The seed program is not built yet: run `python3 scripts/learn.py dev` once, then try again."


def parse(argv: list[str], deps: learn_backup.BackupDeps) -> tuple[int, str]:
    parser = learn_backup.Parser(prog="learn.py sample-test", add_help=False, allow_abbrev=False)
    parser.add_argument("--slot")
    parser.add_argument("--email", required=True)
    args = parser.parse_args(argv)
    return learn_backup.slot_number(deps, args.slot), args.email


def find_user(deps: learn_backup.BackupDeps, number: int, email: str) -> str:
    try:
        done = learn_backup.psql(deps, number, slot.names(number)["database"], USERS_SQL)
    except slot.Failure:
        # The database's own message is dropped: it may quote a row.
        raise slot.Failure(
            f"Cannot read the accounts of slot {number}: start the stack with `python3 scripts/learn.py dev`, "
            "then try again."
        ) from None
    for line in done.stdout.splitlines():
        user_id, _, address = line.partition("\t")
        if address.casefold() == email.casefold():
            return user_id
    raise slot.Failure(f"No account of slot {number} has this address: sign in once with this address, then try again.")


def reason_of(stderr: str) -> str:
    """The first words of the program's message: what follows names files by their ids and addresses."""
    first = (stderr.strip().splitlines() or ["no reason given"])[0]
    return re.split(r" \(|;", first)[0]


def run_program(runner, command: list[str], env: dict[str, str], what: str) -> None:
    try:
        done = runner(command, RUN_TIMEOUT_SECONDS, env=env)
    except FileNotFoundError:
        raise slot.Failure(NOT_BUILT) from None
    except subprocess.TimeoutExpired:
        raise slot.Failure(f"{what} took longer than {RUN_TIMEOUT_SECONDS} s and was stopped.") from None
    if done.returncode != 0:
        raise slot.Failure(f"{what} failed: {reason_of(done.stderr or '')}.")


def seed(
    deps: learn_backup.BackupDeps, runner, binary: Path, env: dict[str, str], fixtures: Path, user_id: str
) -> None:
    with tempfile.TemporaryDirectory(prefix="learn-ielts-sample-test-") as audio:
        build = [sys.executable, str(fixtures / "build_fixtures.py"), "--out", audio]
        run_program(runner, build, env, "Building the sample audio")
        command = [
            str(binary),
            "--user-id",
            user_id,
            "--fixture-dir",
            str(fixtures / "ielts-ai-test-1"),
            "--audio-dir",
            audio,
        ]
        run_program(runner, command, env, "Adding the sample test")
    print('The sample test "AI-written test 1" is now in the library of that account.', file=deps.out)
