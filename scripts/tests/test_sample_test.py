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

USER = "0192f2a0-0000-7000-8000-000000000002"
USERS = f"0192f2a0-0000-7000-8000-000000000001\tother@example.test\n{USER}\tLearner.One@example.test\n"
SECRET = "row-of-somebody@example.org"
SEED_FAILURE = (
    "the file store refused t1_audio2.wav (http://127.0.0.1:19092 said no); "
    f"objects already written: uploads/{USER}/0192f2a0-0000-7000-8000-000000000003\n"
)


class FakeMachine:
    """Answers the account query, the audio build and the seed program."""

    def __init__(self, psql_code=0, missing_binary=False, build_code=0, seed_code=0):
        self.psql_code, self.missing_binary = psql_code, missing_binary
        self.build_code, self.seed_code = build_code, seed_code
        self.sql = []
        self.runs = []
        self.folders = []

    def __call__(self, cmd, timeout, env=None):
        if cmd[0] == "docker":
            self.sql.append(cmd[-1])
            return subprocess.CompletedProcess(cmd, self.psql_code, USERS, SECRET if self.psql_code else "")
        self.runs.append((list(cmd), dict(env or {})))
        if cmd[1].endswith("build_fixtures.py"):
            folder = Path(cmd[cmd.index("--out") + 1])
            (folder / "t1_audio1.wav").write_bytes(b"RIFF")
            self.folders.append(folder)
            return subprocess.CompletedProcess(cmd, self.build_code, "", "")
        if self.missing_binary:
            raise FileNotFoundError(cmd[0])
        text = f"test_id={USER}\n" if not self.seed_code else ""
        return subprocess.CompletedProcess(cmd, self.seed_code, text, SEED_FAILURE if self.seed_code else "")


def run(machine, *arguments):
    out, err = io.StringIO(), io.StringIO()
    environ = {"LEARN_IELTS_SLOT": "2"}
    deps = learn.Deps(out=out, err=err, environ=environ, runner=machine, root=ROOT)
    deps.backup = backup.BackupDeps(slot=slot.Deps(runner=machine), out=out, err=err, environ=environ)
    code = learn.main(["sample-test", *arguments], deps)
    return code, out.getvalue(), err.getvalue()


class SampleTestTest(unittest.TestCase):
    def assert_cleaned(self, machine):
        self.assertEqual(len(machine.folders), 1)
        self.assertFalse(machine.folders[0].exists(), machine.folders[0])

    def test_f03_r01_sample_test_seeds_the_account_with_that_address(self):
        machine = FakeMachine()
        code, out, err = run(machine, "--email", "learner.one@EXAMPLE.test")
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(len(machine.sql), 1)
        self.assertNotIn("learner", machine.sql[0].lower())
        build, seed = machine.runs
        self.assertEqual(build[0][1], str(ROOT / "tests" / "fixtures" / "build_fixtures.py"))
        command, env = seed
        self.assertTrue(command[0].endswith("/debug/content-seed"), command[0])
        self.assertEqual(command[1:3], ["--user-id", USER])
        self.assertEqual(command[3:5], ["--fixture-dir", str(ROOT / "tests" / "fixtures" / "ielts-ai-test-1")])
        self.assertEqual(command[5:], ["--audio-dir", str(machine.folders[0])])
        self.assertTrue(env["DATABASE_URL"].startswith("postgres://content:content_dev@"), env["DATABASE_URL"])
        for name in ("S3_ENDPOINT", "S3_BUCKET"):
            self.assertEqual(env[name], slot.service_env(2)[name])
        self.assertEqual(len(out.strip().splitlines()), 1, out)
        for hidden in (USER, "http", "_dev", "@"):
            self.assertNotIn(hidden, out)
        self.assert_cleaned(machine)

    def test_f03_r01_sample_test_says_what_to_do_when_it_cannot_seed(self):
        unknown = FakeMachine()
        code, out, err = run(unknown, "--email", "nobody@example.test")
        self.assertEqual((code, out, unknown.runs), (1, "", []), err)
        self.assertIn("sign in once with this address, then try again", err)

        down = FakeMachine(psql_code=1)
        code, out, err = run(down, "--email", "other@example.test")
        self.assertEqual((code, out, down.runs), (1, "", []), err)
        self.assertIn("learn.py dev", err)
        self.assertNotIn(SECRET, err)

        for arguments in ((), ("--email",), ("--email", "a@b.test", "--bogus")):
            machine = FakeMachine()
            code, out, _ = run(machine, *arguments)
            self.assertEqual((code, out, machine.runs), (2, "", []), arguments)

        missing = FakeMachine(missing_binary=True)
        code, out, err = run(missing, "--email", "other@example.test")
        self.assertEqual((code, out), (1, ""), err)
        self.assertEqual(len(err.strip().splitlines()), 1, err)
        self.assertIn("learn.py dev", err)
        self.assert_cleaned(missing)

        for machine in (FakeMachine(seed_code=1), FakeMachine(build_code=1)):
            code, out, err = run(machine, "--email", "other@example.test")
            self.assertEqual((code, out), (1, ""), err)
            self.assertEqual(len(err.strip().splitlines()), 1, err)
            for hidden in (USER, "http", "uploads/"):
                self.assertNotIn(hidden, err)
            self.assert_cleaned(machine)
        refused = FakeMachine(seed_code=1)
        self.assertIn("the file store refused t1_audio2.wav", run(refused, "--email", "other@example.test")[2])


if __name__ == "__main__":
    unittest.main()
