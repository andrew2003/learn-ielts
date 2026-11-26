"""Helpers for tests that need a real temporary git repository."""

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
GUARD = ROOT / "scripts" / "repo_guard.py"
INSTALLER = ROOT / "scripts" / "install_hooks.py"
HOOK = ROOT / "scripts" / "hooks" / "pre-push"


def git_env():
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env["GIT_CONFIG_GLOBAL"] = os.devnull
    env["GIT_CONFIG_SYSTEM"] = os.devnull
    return env


def git(cwd, *args, check=True):
    result = subprocess.run(["git", *args], cwd=cwd, env=git_env(), capture_output=True, text=True, check=False)
    if check and result.returncode:
        raise AssertionError(f"git {' '.join(args)} failed: {result.stderr}")
    return result


def temp_folder(test):
    folder = Path(tempfile.mkdtemp())
    test.addCleanup(shutil.rmtree, folder, True)
    return folder


def make_repo(test, bare=False):
    folder = temp_folder(test)
    git(folder, "init", "-q", "-b", "main", *(["--bare"] if bare else []))
    if not bare:
        configure(folder)
    return folder


def configure(folder):
    git(folder, "config", "user.name", "tester")
    git(folder, "config", "user.email", "tester@example.com")
    git(folder, "config", "commit.gpgsign", "false")


def write(folder, name, content):
    path = folder / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content if isinstance(content, bytes) else content.encode())


def commit_all(folder, message="change"):
    git(folder, "add", "-f", "-A")
    git(folder, "commit", "-q", "--allow-empty", "-m", message)
    return git(folder, "rev-parse", "HEAD").stdout.strip()


def run_guard(folder, *args):
    result = subprocess.run(
        ["python3", str(GUARD), *args], cwd=folder, env=git_env(), capture_output=True, text=True, check=False
    )
    return result.returncode, result.stdout + result.stderr
