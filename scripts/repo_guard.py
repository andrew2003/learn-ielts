#!/usr/bin/env python3
"""Repository guard: keep books, audio, keys, local-only files and language slips out of Git.

Commands (exit 0 clean, 1 findings, 2 usage):
  files                  tracked files: forbidden types, magic bytes, names, size, keys, trace words
  language               Vietnamese text outside the allowed places
  migrations --base REF  merged migrations are never edited, deleted or renamed
  all [--base REF]       everything above (migrations only when a base is given)

One finding per line: "rule path[:line] message". The matched text is never printed.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
import unicodedata
from pathlib import Path, PurePosixPath

MAX_FILE_BYTES = 2 * 1024 * 1024
SIZE_ALLOWED = {"pnpm-lock.yaml", "Cargo.lock"}
FORBIDDEN_EXTENSIONS = {
    ".pdf", ".epub", ".mobi", ".azw3", ".djvu",
    ".mp3", ".wav", ".m4a", ".flac", ".ogg", ".opus", ".aac", ".wma",
}  # fmt: skip
KEY_EXTENSIONS = {".pem", ".key", ".p12", ".jks", ".keystore"}
LOCAL_ONLY_PREFIXES = ("docs/", "work/", "owner/", ".claude/")
LOCAL_ONLY_NAMES = {"CLAUDE" + ".md", "CLAUDE.local.md", "HUONG-DAN.md", "AGENTS.md"}
LANGUAGE_ALLOWED_PREFIXES = ("content/", "docs/", "owner/", "work/", ".github/", "scripts/", "tests/fixtures/")
LANGUAGE_SKIP_NAMES = {"pnpm-lock.yaml", "Cargo.lock"}
TEXT_PROBE_BYTES = 8192

SECRET = re.compile(
    r"sk-ant-[\w-]{20,}|sk-(proj-)?[A-Za-z0-9]{32,}|gh[pousr]_[A-Za-z0-9]{30,}|github_pat_\w{30,}"
    r"|AKIA[0-9A-Z]{16}|AIza[\w-]{30,}|\bre_[A-Za-z0-9]{8,}_[A-Za-z0-9]{16,}|\b\d{8,10}:AA[\w-]{30,}"
    r"|-----BEGIN [A-Z ]*PRIVATE KEY-----"
)
TRACE_PARTS = [
    "claude" + r" code",
    "co-authored" + r"-by:.*claude",
    r"generated (with|by) .{0,20}(claude|chatgpt|copilot)",
    "claude" + r"\.ai/code",
    "claude" + r"\.md",
    "learn_ielts" + "_role",
    r"\b(Q\u0110|VC|HB)-\d+",
    r"\bwork" + r"/(tasks|reports|reviews)\b",
    r"\bas an" + r" ai\b",
]
TRACE = re.compile("|".join(TRACE_PARTS), re.IGNORECASE)
MIGRATION_FOLDER = re.compile(r"^services/[^/]+/migrations/")
MIGRATION_VERSION = re.compile(r"^(\d{14})_")
HORN_HOOK_DOT = {"\u031b", "\u0309", "\u0323"}

Finding = tuple[str, str, str]


def git(*args: str) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(["git", *args], capture_output=True, check=False)


def tracked_files() -> list[str]:
    result = git("ls-files", "-z")
    if result.returncode:
        raise SystemExit("repo_guard: this folder is not a Git repository")
    return [item.decode("utf-8", "surrogateescape") for item in result.stdout.split(b"\0") if item]


def read_head(path: Path) -> bytes | None:
    try:
        if path.is_symlink() or not path.is_file():
            return None
        with open(path, "rb") as handle:
            return handle.read(16)
    except OSError:
        return None


def magic_name(head: bytes) -> str | None:
    if head.startswith(b"%PDF-"):
        return "PDF document"
    if head.startswith(b"ID3"):
        return "MP3 audio"
    if head[:4] == b"RIFF" and head[8:12] == b"WAVE":
        return "WAV audio"
    if head.startswith(b"OggS"):
        return "Ogg audio"
    if head.startswith(b"fLaC"):
        return "FLAC audio"
    if head[4:8] == b"ftyp":
        return "MP4 or M4A media"
    if head[:2] in (b"\xff\xfb", b"\xff\xf3", b"\xff\xf2"):
        return "MPEG audio"
    return None


def forbidden_name(path: str) -> str | None:
    pure = PurePosixPath(path)
    name = pure.name
    if name == ".env" or (name.startswith(".env.") and name != ".env.example"):
        return "environment file with possible keys"
    if pure.suffix.lower() in KEY_EXTENSIONS or name.startswith("id_rsa") or name == "secrets.env":
        return "key file"
    return None


def local_only(path: str) -> bool:
    return path.startswith(LOCAL_ONLY_PREFIXES) or PurePosixPath(path).name in LOCAL_ONLY_NAMES


def is_text(data: bytes) -> bool:
    return b"\0" not in data[:TEXT_PROBE_BYTES]


def file_findings(path: str, root: Path) -> list[Finding]:
    found: list[Finding] = []
    full = root / path
    name = PurePosixPath(path).name
    if PurePosixPath(path).suffix.lower() in FORBIDDEN_EXTENSIONS:
        found.append(("extension", path, "book or audio files never go to Git"))
    reason = forbidden_name(path)
    if reason:
        found.append(("name", path, reason))
    if local_only(path):
        found.append(("local-only", path, "this file is local only and must not be tracked"))
    head = read_head(full)
    if head is None:
        return found
    kind = magic_name(head)
    if kind:
        found.append(("magic", path, f"content looks like a {kind}"))
    if full.stat().st_size > MAX_FILE_BYTES and name not in SIZE_ALLOWED:
        found.append(("size", path, f"file is larger than {MAX_FILE_BYTES} bytes"))
        return found
    data = full.read_bytes()
    if not is_text(data) or name in SIZE_ALLOWED:
        return found
    for number, line in enumerate(data.decode("utf-8", "replace").splitlines(), 1):
        if SECRET.search(line):
            found.append(("secret", f"{path}:{number}", "key-like string"))
        if TRACE.search(line):
            found.append(("trace", f"{path}:{number}", "words that must not be in a public repository"))
    return found


def check_files(root: Path) -> list[Finding]:
    found: list[Finding] = []
    for path in tracked_files():
        found.extend(file_findings(path, root))
    return found


def is_vietnamese(line: str) -> bool:
    for char in line:
        if char in "đĐ":
            return True
        if ord(char) > 0x7F and HORN_HOOK_DOT & set(unicodedata.normalize("NFD", char)):
            return True
    return False


def check_language(root: Path) -> list[Finding]:
    found: list[Finding] = []
    for path in tracked_files():
        name = PurePosixPath(path).name
        parts = PurePosixPath(path).parts
        if path.startswith(LANGUAGE_ALLOWED_PREFIXES) or "locales" in parts[:-1] or name in LANGUAGE_SKIP_NAMES:
            continue
        full = root / path
        if read_head(full) is None:
            continue
        data = full.read_bytes()
        if not is_text(data):
            continue
        for number, line in enumerate(data.decode("utf-8", "replace").splitlines(), 1):
            if is_vietnamese(line):
                found.append(("language", f"{path}:{number}", "Vietnamese text outside the allowed places"))
    return found


def check_migrations(base: str) -> list[Finding]:
    if git("rev-parse", "--verify", "-q", f"{base}^{{commit}}").returncode:
        print(f"repo_guard: base {base!r} does not exist; fetch it first (for example git fetch origin)", file=sys.stderr)
        raise SystemExit(2)
    diff = git("diff", "--name-status", "--no-renames", "-z", f"{base}...HEAD")
    if diff.returncode:
        print(f"repo_guard: cannot compare with {base!r}: {diff.stderr.decode(errors='replace').strip()}", file=sys.stderr)
        raise SystemExit(2)
    fields = [item.decode("utf-8", "surrogateescape") for item in diff.stdout.split(b"\0") if item]
    found: list[Finding] = []
    added: list[str] = []
    for status, path in zip(fields[::2], fields[1::2]):
        if not MIGRATION_FOLDER.match(path):
            continue
        if status.startswith("A"):
            added.append(path)
        else:
            found.append(("migration", path, "a merged migration is never edited, deleted or renamed"))
    tracked = [path for path in tracked_files() if MIGRATION_FOLDER.match(path)]
    for path in added:
        folder, version = str(PurePosixPath(path).parent), MIGRATION_VERSION.match(PurePosixPath(path).name)
        if not version:
            continue
        same = [
            other
            for other in tracked
            if other != path
            and str(PurePosixPath(other).parent) == folder
            and PurePosixPath(other).name.startswith(version.group(1) + "_")
        ]
        if same:
            found.append(("migration", path, f"version {version.group(1)} is used twice in this folder"))
    return found


def parser() -> argparse.ArgumentParser:
    top = argparse.ArgumentParser(prog="repo_guard.py", description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    commands = top.add_subparsers(dest="command", required=True)
    commands.add_parser("files")
    commands.add_parser("language")
    commands.add_parser("migrations").add_argument("--base", required=True)
    commands.add_parser("all").add_argument("--base")
    return top


def main(argv: list[str]) -> int:
    args = parser().parse_args(argv)
    root = Path(git("rev-parse", "--show-toplevel").stdout.decode().strip() or ".")
    found: list[Finding] = []
    if args.command in ("files", "all"):
        found += check_files(root)
    if args.command in ("language", "all"):
        found += check_language(root)
    if args.command == "migrations" or (args.command == "all" and args.base):
        found += check_migrations(args.base)
    for rule, where, message in found:
        print(f"{rule} {where} {message}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
