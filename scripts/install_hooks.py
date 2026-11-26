#!/usr/bin/env python3
"""Install the pre-push hook of this repository.

python3 scripts/install_hooks.py [--hooks-dir DIR] [--force] [--check]
The default folder is the hooks folder shared by every worktree of this clone.
Other hooks in the folder are never touched.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path

SOURCE = Path(__file__).resolve().parent / "hooks" / "pre-push"
MARKER = "# learn-ielts pre-push"
MODE = 0o755


def default_hooks_dir() -> Path:
    result = subprocess.run(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"], capture_output=True, text=True, check=False
    )
    if result.returncode:
        raise SystemExit("install_hooks: run this inside the repository, or pass --hooks-dir")
    return Path(result.stdout.strip()) / "hooks"


def has_marker(path: Path) -> bool:
    return MARKER in path.read_text(errors="replace").splitlines()[:3]


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hooks-dir", type=Path)
    parser.add_argument("--force", action="store_true", help="replace a pre-push hook that is not from this repository")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)
    target = (args.hooks_dir or default_hooks_dir()) / "pre-push"
    content = SOURCE.read_bytes()
    if args.check:
        same = target.is_file() and target.read_bytes() == content and os.access(target, os.X_OK)
        print(f"{target} {'is up to date' if same else 'is missing or different'}")
        return 0 if same else 1
    if target.exists() and not args.force and not has_marker(target):
        print(f"install_hooks: {target} is not from this repository; use --force to replace it", file=sys.stderr)
        return 1
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(content)
    target.chmod(MODE)
    print(f"installed {target}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
