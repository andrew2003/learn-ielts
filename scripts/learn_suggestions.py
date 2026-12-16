"""How often the learner accepted the suggested cause of a mistake, from the slot's database."""

from __future__ import annotations

import re

import learn_backup
from learn_slot import slot

COMMANDS = ("suggestions",)
TEST_ACCOUNT = re.compile(r"e2e-.*@example\.test")
# Fixed text: nothing the caller types goes into it. The newest diagnosis of a question wins.
NEWEST_SQL = (
    "SELECT u.email, d.system_cause, d.final_cause, d.guessed FROM ("
    "SELECT DISTINCT ON (user_id, attempt_id, question_ids) user_id, system_cause, final_cause, guessed "
    "FROM learning.diagnoses ORDER BY user_id, attempt_id, question_ids, created_at DESC, id DESC"
    ") d JOIN identity.users u ON u.id = d.user_id"
)


def read_rows(deps: learn_backup.BackupDeps, number: int) -> list[list[str]]:
    try:
        done = learn_backup.psql(deps, number, slot.names(number)["database"], NEWEST_SQL)
    except slot.Failure:
        # The database's own message is dropped: it may quote a row.
        raise slot.Failure(
            f"Cannot read the diagnoses of slot {number}: start the stack with `python3 scripts/learn.py dev`, "
            "then try again."
        ) from None
    return [line.split("\t") for line in done.stdout.splitlines() if line]


def wanted(address: str, email: str | None, include_test_accounts: bool) -> bool:
    if email is not None:
        return address.casefold() == email.casefold()
    return include_test_accounts or TEST_ACCOUNT.fullmatch(address) is None


def report(rows: list[tuple[str, str, bool]]) -> list[str]:
    """`rows` are (suggested cause or empty, chosen cause, guessed)."""
    kept = [(system, final) for system, final, guessed in rows if not guessed]
    by_cause: dict[str, list[bool]] = {}
    for system, final in kept:
        if system:
            by_cause.setdefault(system, []).append(system == final)
    suggested = sum(len(found) for found in by_cause.values())
    accepted = sum(sum(found) for found in by_cause.values())
    share = (
        f"{accepted} of {suggested} ({round(100 * accepted / suggested)}%)" if suggested else "no suggested cause yet"
    )
    lines = [
        f"Diagnoses: {len(kept)} (guesses left out: {len(rows) - len(kept)})",
        f"With a suggested cause: {suggested}",
        f"Accepted: {share}",
        f"No suggested cause: {len(kept) - suggested}",
    ]
    if by_cause:
        lines.append("By suggested cause:")
        lines += [f"  {cause}: {sum(found)} of {len(found)}" for cause, found in sorted(by_cause.items())]
    return lines


def main(argv: list[str], deps: learn_backup.BackupDeps) -> int:
    parser = learn_backup.Parser(prog="learn.py suggestions", add_help=False, allow_abbrev=False)
    parser.add_argument("--slot")
    parser.add_argument("--email")
    parser.add_argument("--include-test-accounts", action="store_true")
    args = parser.parse_args(argv)
    number = learn_backup.slot_number(deps, args.slot)
    rows = [
        (system, final, guessed == "t")
        for address, system, final, guessed in read_rows(deps, number)
        if wanted(address, args.email, args.include_test_accounts)
    ]
    print("\n".join(report(rows)), file=deps.out)
    return 0
