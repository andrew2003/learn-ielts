import io
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
ROOT = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
import learn  # noqa: E402
import learn_backup as backup  # noqa: E402
from learn_slot import slot  # noqa: E402

SOURCES = ["enwiktionary", "viwiktionary", "cmudict", "cefr-j", "octanove"]
SECRET = "row-of-somebody@example.org"


class FakeMachine:
    """Answers the psql call with the imported sources, and every run of the dictionary binary."""

    def __init__(self, listed=(), psql_code=0, psql_stderr="", missing_binary=False, failing=None):
        self.listed, self.psql_code, self.psql_stderr = list(listed), psql_code, psql_stderr
        self.missing_binary, self.failing = missing_binary, failing
        self.runs = []

    def __call__(self, cmd, timeout, env=None):
        if cmd[0] == "docker":
            text = "".join(source + "\n" for source in self.listed)
            return subprocess.CompletedProcess(cmd, self.psql_code, text, self.psql_stderr)
        if self.missing_binary:
            raise FileNotFoundError(cmd[0])
        self.runs.append((list(cmd), dict(env or {})))
        code = 1 if self.failing and self.failing in cmd else 0
        return subprocess.CompletedProcess(cmd, code, "", SECRET if code else "")


def run(machine, *arguments, environ=None):
    out, err = io.StringIO(), io.StringIO()
    environ = {"LEARN_IELTS_SLOT": "2", **(environ or {})}
    deps = learn.Deps(out=out, err=err, environ=environ, runner=machine, root=ROOT)
    deps.backup = backup.BackupDeps(slot=slot.Deps(runner=machine), out=out, err=err, environ=environ)
    code = learn.main(["samples", *arguments], deps)
    return code, out.getvalue(), err.getvalue()


def imported(machine):
    return [cmd[cmd.index("--source") + 1] for cmd, _ in machine.runs if "import" in cmd]


class SamplesTest(unittest.TestCase):
    def test_f07_r02_samples_fill_only_empty_sources(self):
        machine = FakeMachine()
        code, out, err = run(machine)
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(imported(machine), SOURCES)
        self.assertEqual(machine.runs[-1][0][1:], ["decks"])
        self.assertEqual(len(machine.runs), len(SOURCES) + 1)
        for cmd, env in machine.runs:
            self.assertTrue(cmd[0].endswith("/debug/learning-dictionary"), cmd[0])
            self.assertTrue(env["DATABASE_URL"].startswith("postgres://learning:learning_dev@"), env["DATABASE_URL"])
            self.assertNotEqual(env["DATABASE_URL"], slot.service_env(2)["DATABASE_URL"])
        for cmd, _ in machine.runs[:-1]:
            self.assertTrue(Path(cmd[-1]).is_file(), cmd[-1])
            self.assertEqual(Path(cmd[-1]).parent, ROOT / "tests" / "fixtures" / "dictionary")
        self.assertEqual(len(out.strip().splitlines()), 1, out)
        self.assertIn("enwiktionary", out)

    def test_f07_r02_samples_never_replace_an_imported_source(self):
        machine = FakeMachine(listed=["enwiktionary", "cefr-j"])
        code, out, err = run(machine)
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(imported(machine), ["viwiktionary", "cmudict", "octanove"])
        self.assertEqual(machine.runs[-1][0][1:], ["decks"])
        self.assertIn("kept: enwiktionary, cefr-j", out)

        full = FakeMachine(listed=SOURCES)
        code, out, _ = run(full)
        self.assertEqual(code, 0)
        self.assertEqual([cmd[1:] for cmd, _ in full.runs], [["decks"]])
        self.assertIn("loaded: none", out)

    def test_f07_r02_samples_say_what_to_do_when_the_stack_is_down(self):
        cases = [
            (FakeMachine(psql_code=1, psql_stderr=f'relation "x" does not exist {SECRET}'), 1, "learn.py dev"),
            (FakeMachine(missing_binary=True), 1, "learn.py dev"),
            (FakeMachine(failing="cmudict"), 1, "cmudict"),
        ]
        for machine, expected, words in cases:
            code, out, err = run(machine)
            self.assertEqual((code, out), (expected, ""), err)
            self.assertEqual(len(err.strip().splitlines()), 1, err)
            self.assertIn(words, err)
            self.assertNotIn(SECRET, err)
            self.assertNotIn("relation", err)
        for arguments in (("--bogus",), ("--slot", "x"), ("extra",)):
            machine = FakeMachine()
            code, out, _ = run(machine, *arguments)
            self.assertEqual((code, out, machine.runs), (2, "", []), arguments)


if __name__ == "__main__":
    unittest.main()
