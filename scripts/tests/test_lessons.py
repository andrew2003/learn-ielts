import io
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
ROOT = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
import learn  # noqa: E402
import learn_backup as backup  # noqa: E402
from learn_slot import slot  # noqa: E402

SECRET = "row-of-somebody@example.org"
STATUS = """GR-1-01 v1 published exercises=16 batch=slice-4
GR-1-02 v1 draft exercises=16
GR-1-03 v1 checked exercises=16
GR-1-04 v1 retired exercises=16
GR-2-01 v1 published exercises=16 batch=slice-4
GR-2-01 v2 checked exercises=16
GR-2-02 v1 checked exercises=16
GR-2-02 v2 draft exercises=16
"""
CHECKED = ["GR-1-03", "GR-2-01"]


class FakeMachine:
    """Answers the database probe and every run of the lesson program."""

    def __init__(self, status=STATUS, psql_code=0, missing_binary=False, failing=None):
        self.status, self.psql_code = status, psql_code
        self.missing_binary, self.failing = missing_binary, failing
        self.runs = []

    def __call__(self, cmd, timeout, env=None):
        if cmd[0] == "docker":
            return subprocess.CompletedProcess(cmd, self.psql_code, "1\n", SECRET if self.psql_code else "")
        if self.missing_binary:
            raise FileNotFoundError(cmd[0])
        self.runs.append((list(cmd), dict(env or {})))
        verb = cmd[1]
        if verb == self.failing:
            return subprocess.CompletedProcess(cmd, 1, f"topics/{verb}: a problem\n", f"failed: {verb} refused\n")
        return subprocess.CompletedProcess(cmd, 0, self.status if verb == "status" else "topics 60\n", "")

    def verbs(self):
        return [cmd[1] for cmd, _ in self.runs]


def run(machine, *arguments):
    out, err = io.StringIO(), io.StringIO()
    environ = {"LEARN_IELTS_SLOT": "2"}
    deps = learn.Deps(out=out, err=err, environ=environ, runner=machine, root=ROOT)
    deps.backup = backup.BackupDeps(slot=slot.Deps(runner=machine), out=out, err=err, environ=environ)
    code = learn.main(["lessons", *arguments], deps)
    return code, out.getvalue(), err.getvalue()


class LessonsTest(unittest.TestCase):
    def test_f08_r12_lessons_publishes_only_checked_topics(self):
        machine = FakeMachine()
        code, out, err = run(machine)
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(machine.verbs(), ["load", "status", "publish"])
        for cmd, env in machine.runs:
            self.assertTrue(cmd[0].endswith("/debug/learning-grammar"), cmd[0])
            self.assertTrue(env["DATABASE_URL"].startswith("postgres://learning:learning_dev@"), env["DATABASE_URL"])
            self.assertNotEqual(env["DATABASE_URL"], slot.service_env(2)["DATABASE_URL"])
        self.assertEqual(machine.runs[0][0][2:], [str(ROOT / "content" / "grammar")])
        self.assertEqual(machine.runs[2][0][2:], ["--batch", "slice-4", *CHECKED])
        self.assertEqual(len(out.strip().splitlines()), 1, out)
        self.assertIn("published now: 2", out)
        self.assertIn("already published: 1", out)
        self.assertIn("still draft: 2", out)

        named = FakeMachine()
        self.assertEqual(run(named, "--batch", "second", "--slot", "3")[0], 0)
        self.assertEqual(named.runs[2][0][2:4], ["--batch", "second"])
        self.assertIn(":15435/", named.runs[2][1]["DATABASE_URL"])

    def test_f08_r12_lessons_twice_publishes_nothing_the_second_time(self):
        machine = FakeMachine(status="GR-1-01 v1 published exercises=16 batch=slice-4\n")
        code, out, err = run(machine)
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(machine.verbs(), ["load", "status"])
        self.assertIn("published now: 0", out)
        self.assertIn("already published: 1", out)

    def test_f08_r12_lessons_says_what_failed(self):
        for machine in (FakeMachine(psql_code=1), FakeMachine(missing_binary=True)):
            code, out, err = run(machine)
            self.assertEqual((code, out), (1, ""), err)
            self.assertEqual(len(err.strip().splitlines()), 1, err)
            self.assertIn("learn.py dev", err)
            self.assertNotIn(SECRET, err)
            self.assertEqual(machine.runs, [])

        for verb, expected in (("load", ["load"]), ("publish", ["load", "status", "publish"])):
            machine = FakeMachine(failing=verb)
            code, out, err = run(machine)
            self.assertEqual((code, out), (1, ""), err)
            self.assertEqual(machine.verbs(), expected)
            self.assertIn(f"topics/{verb}: a problem", err)
            self.assertIn(f"failed: {verb} refused", err)

        for arguments in (("--bogus",), ("--slot", "x"), ("--batch",), ("extra",)):
            machine = FakeMachine()
            code, out, _ = run(machine, *arguments)
            self.assertEqual((code, out, machine.runs), (2, "", []), arguments)


if __name__ == "__main__":
    unittest.main()
