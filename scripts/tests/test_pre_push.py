import stat
import subprocess
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import gitrepo  # noqa: E402
from gitrepo import commit_all, configure, git, git_env, make_repo, temp_folder, write  # noqa: E402


def install(folder, *extra):
    return subprocess.run(
        ["python3", str(gitrepo.INSTALLER), "--hooks-dir", str(folder / ".git" / "hooks"), *extra],
        cwd=folder,
        env=git_env(),
        capture_output=True,
        text=True,
        check=False,
    )


class Workspace:
    """A bare remote and a clone of it with the hook installed."""

    def __init__(self, test):
        self.remote = make_repo(test, bare=True)
        self.clone = temp_folder(test) / "w"
        git(self.remote, "clone", "-q", str(self.remote), str(self.clone))
        configure(self.clone)
        write(self.clone, "a.txt", "one")
        self.first = commit_all(self.clone, "first")
        result = install(self.clone)
        assert result.returncode == 0, result.stderr

    def push(self, *args):
        return git(self.clone, "push", "-q", "origin", *args, check=False)

    def remote_ref(self, ref):
        result = git(self.remote, "rev-parse", "--verify", "-q", ref, check=False)
        return result.stdout.strip()


class PrePushTest(unittest.TestCase):
    def test_t1_07_pre_push_blocks_main(self):
        work = Workspace(self)
        for args in (["HEAD:main"], ["HEAD:refs/heads/main"]):
            result = work.push(*args)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("pull request", result.stderr)
            self.assertEqual(work.remote_ref("refs/heads/main"), "")
        self.assertEqual(work.push("HEAD:feat/x").returncode, 0)
        git(work.clone, "branch", "-q", "feat", work.first)
        result = work.push("feat:main")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(work.remote_ref("refs/heads/main"), "")
        result = work.push(":main")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(work.remote_ref("refs/heads/feat/x"), work.first)

    def test_t1_07_pre_push_blocks_force_and_allows_fast_forward(self):
        work = Workspace(self)
        self.assertEqual(work.push("HEAD:feat/a").returncode, 0)
        write(work.clone, "a.txt", "two")
        second = commit_all(work.clone, "second")
        self.assertEqual(work.push("HEAD:feat/a").returncode, 0)
        self.assertEqual(work.remote_ref("refs/heads/feat/a"), second)

        git(work.clone, "reset", "-q", "--hard", work.first)
        write(work.clone, "a.txt", "rewritten")
        commit_all(work.clone, "rewritten")
        result = work.push("--force", "HEAD:feat/a")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(work.remote_ref("refs/heads/feat/a"), second)
        result = work.push("--force-with-lease", "HEAD:feat/a")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(work.remote_ref("refs/heads/feat/a"), second)

        self.assertEqual(work.push("HEAD:feat/b").returncode, 0)
        git(work.clone, "tag", "v1")
        self.assertEqual(work.push("v1").returncode, 0)
        self.assertEqual(work.push("--delete", "feat/b").returncode, 0)
        self.assertEqual(work.remote_ref("refs/heads/feat/b"), "")

    def test_t1_07_pre_push_missing_remote_object(self):
        work = Workspace(self)
        unknown = "1234567890abcdef1234567890abcdef12345678"
        lines = f"refs/heads/feat/a {work.first} refs/heads/feat/a {unknown}\n"
        result = subprocess.run(
            ["python3", str(gitrepo.HOOK), "origin", "https://user:secret@example.com/r.git"],
            input=lines,
            cwd=work.clone,
            env=git_env(),
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("fetch first", result.stderr)
        self.assertNotIn("secret", result.stderr + result.stdout)

    def test_pre_push_allows_empty_input_and_new_branch_lines(self):
        work = Workspace(self)
        zeros = "0" * 40
        for lines in ("", f"refs/heads/feat/n {work.first} refs/heads/feat/n {zeros}\n"):
            result = subprocess.run(
                ["python3", str(gitrepo.HOOK), "origin", "url"],
                input=lines,
                cwd=work.clone,
                env=git_env(),
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)


class InstallerTest(unittest.TestCase):
    def test_t1_07_installer_idempotent_and_safe(self):
        folder = temp_folder(self)
        hooks = folder / "hooks"
        hooks.mkdir()
        (hooks / "pre-commit").write_text("keep me")
        (hooks / "commit-msg").write_text("keep me too")
        command = ["python3", str(gitrepo.INSTALLER), "--hooks-dir", str(hooks)]

        check = subprocess.run([*command, "--check"], capture_output=True, text=True, check=False)
        self.assertEqual(check.returncode, 1)
        first = subprocess.run(command, capture_output=True, text=True, check=False)
        self.assertEqual(first.returncode, 0, first.stderr)
        self.assertIn(str(hooks / "pre-push"), first.stdout)
        installed = hooks / "pre-push"
        self.assertEqual(installed.read_bytes(), gitrepo.HOOK.read_bytes())
        self.assertEqual(stat.S_IMODE(installed.stat().st_mode), 0o755)
        self.assertEqual(subprocess.run(command, capture_output=True, text=True, check=False).returncode, 0)
        self.assertEqual(installed.read_bytes(), gitrepo.HOOK.read_bytes())
        self.assertEqual(subprocess.run([*command, "--check"], capture_output=True, check=False).returncode, 0)
        self.assertEqual((hooks / "pre-commit").read_text(), "keep me")
        self.assertEqual((hooks / "commit-msg").read_text(), "keep me too")

        installed.write_text("#!/bin/sh\necho mine\n")
        refused = subprocess.run(command, capture_output=True, text=True, check=False)
        self.assertEqual(refused.returncode, 1)
        self.assertIn("--force", refused.stderr)
        self.assertEqual(installed.read_text(), "#!/bin/sh\necho mine\n")
        self.assertEqual(subprocess.run([*command, "--check"], capture_output=True, check=False).returncode, 1)
        forced = subprocess.run([*command, "--force"], capture_output=True, text=True, check=False)
        self.assertEqual(forced.returncode, 0)
        self.assertEqual(installed.read_bytes(), gitrepo.HOOK.read_bytes())

    def test_installer_default_dir_is_the_git_common_dir(self):
        repo = make_repo(self)
        result = subprocess.run(
            ["python3", str(gitrepo.INSTALLER)], cwd=repo, env=git_env(), capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((repo / ".git" / "hooks" / "pre-push").exists())

    def test_hook_file_is_executable_with_marker(self):
        text = gitrepo.HOOK.read_text()
        self.assertTrue(text.startswith("#!/usr/bin/env python3\n# learn-ielts pre-push\n"))
        self.assertTrue(gitrepo.HOOK.stat().st_mode & stat.S_IXUSR)


if __name__ == "__main__":
    unittest.main()
