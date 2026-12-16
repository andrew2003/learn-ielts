import io
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
import learn  # noqa: E402
import learn_backup as backup  # noqa: E402
from learn_slot import slot  # noqa: E402

LEARNER = "learner@example.org"
OTHER = "other@example.org"
BOT = "e2e-flow-0a1b2c3d@example.test"
QUOTED = "nobody' OR '1'='1@example.org"


def row(email, system, final, guessed=False):
    return "\t".join([email, system, final, "t" if guessed else "f"])


class FakeDocker:
    """Answers the one psql call with tab-separated rows, or fails like a stopped database."""

    def __init__(self, rows=(), returncode=0, stderr="", missing=False):
        self.rows, self.returncode, self.stderr, self.missing = list(rows), returncode, stderr, missing
        self.calls = []

    def __call__(self, cmd, timeout, env=None):
        if self.missing:
            raise FileNotFoundError("docker")
        self.calls.append(list(cmd))
        text = "".join(line + "\n" for line in self.rows)
        return subprocess.CompletedProcess(cmd, self.returncode, text, self.stderr)


def run(docker, *arguments, environ=None):
    out, err = io.StringIO(), io.StringIO()
    deps = learn.Deps(out=out, err=err, environ=environ or {})
    deps.backup = backup.BackupDeps(slot=slot.Deps(runner=docker), out=out, err=err, environ=deps.environ)
    code = learn.main(["suggestions", *arguments], deps)
    return code, out.getvalue(), err.getvalue()


class SuggestionsTest(unittest.TestCase):
    def test_f03_r11_suggestions_counts_accepted_causes(self):
        docker = FakeDocker([
            row(LEARNER, "SPELLING", "SPELLING"),
            row(LEARNER, "SPELLING", "SPELLING"),
            row(LEARNER, "UNKNOWN_WORD", "UNKNOWN_WORD"),
            row(LEARNER, "NOT_IN_TIME", "NOT_IN_TIME"),
            row(LEARNER, "NOT_HEARD", "CARELESS"),
            row(LEARNER, "", "OTHER"),
            row(LEARNER, "SPELLING", "CARELESS", guessed=True),
        ])  # fmt: skip
        code, out, err = run(docker)
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(
            out.splitlines(),
            [
                "Diagnoses: 6 (guesses left out: 1)",
                "With a suggested cause: 5",
                "Accepted: 4 of 5 (80%)",
                "No suggested cause: 1",
                "By suggested cause:",
                "  NOT_HEARD: 0 of 1",
                "  NOT_IN_TIME: 1 of 1",
                "  SPELLING: 2 of 2",
                "  UNKNOWN_WORD: 1 of 1",
            ],
        )
        sql = docker.calls[0][docker.calls[0].index("-c") + 1]
        self.assertTrue(sql.startswith("SELECT"), sql)
        self.assertIn("DISTINCT ON (user_id, attempt_id, question_ids)", sql)

    def test_f03_r11_suggestions_leaves_test_accounts_out_and_filters_by_email(self):
        rows = [
            row(LEARNER, "SPELLING", "SPELLING"),
            row(OTHER, "SPELLING", "CARELESS"),
            row(BOT, "TRAP", "TRAP"),
        ]
        cases = [
            ((), "Accepted: 1 of 2 (50%)"),
            (("--include-test-accounts",), "Accepted: 2 of 3 (67%)"),
            (("--email", LEARNER), "Accepted: 1 of 1 (100%)"),
            (("--email", BOT), "Accepted: 1 of 1 (100%)"),
            (("--email", QUOTED), "Accepted: no suggested cause yet"),
        ]
        for arguments, expected in cases:
            with self.subTest(arguments=arguments):
                docker = FakeDocker(rows)
                code, out, err = run(docker, *arguments)
                self.assertEqual((code, err), (0, ""))
                self.assertIn(expected, out.splitlines())
                command = " ".join(docker.calls[0])
                for address in (LEARNER, OTHER, BOT, "nobody"):
                    self.assertNotIn(address, out)
                    self.assertNotIn(address, command)

    def test_f03_r11_suggestions_with_nothing_or_no_database_says_so(self):
        code, out, err = run(FakeDocker())
        self.assertEqual((code, err), (0, ""))
        self.assertIn("Diagnoses: 0 (guesses left out: 0)", out)
        self.assertIn("Accepted: no suggested cause yet", out)

        broken = [
            FakeDocker(returncode=1, stderr=f'ERROR:  relation "learning.diagnoses" does not exist {LEARNER}'),
            FakeDocker(returncode=1, stderr='service "postgres" is not running'),
            FakeDocker(missing=True),
        ]
        for docker in broken:
            code, out, err = run(docker)
            self.assertEqual((code, out), (1, ""))
            self.assertEqual(len(err.strip().splitlines()), 1, err)
            self.assertIn("python3 scripts/learn.py dev", err)
            self.assertNotIn(LEARNER, err)
            self.assertNotIn("relation", err)

    def test_f03_r11_suggestions_takes_the_slot_and_refuses_unknown_arguments(self):
        for arguments, environ, project in [
            ((), {}, "learn-ielts-s0"),
            ((), {"LEARN_IELTS_SLOT": "2"}, "learn-ielts-s2"),
            (("--slot", "3"), {"LEARN_IELTS_SLOT": "2"}, "learn-ielts-s3"),
        ]:
            docker = FakeDocker()
            self.assertEqual(run(docker, *arguments, environ=environ)[0], 0)
            self.assertIn(project, docker.calls[0])
        for arguments in (("--bogus",), ("--slot", "x"), ("extra",), ("--email",)):
            docker = FakeDocker()
            code, out, _ = run(docker, *arguments)
            self.assertEqual((code, out, docker.calls), (2, "", []), arguments)


if __name__ == "__main__":
    unittest.main()
