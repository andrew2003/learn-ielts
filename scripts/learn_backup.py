"""Encrypted backup of Postgres and uploaded files, and restore into a temporary database."""

from __future__ import annotations

import argparse
import base64
import contextlib
import dataclasses
import datetime
import hashlib
import io
import json
import os
import re
import secrets
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ElementTree
from dataclasses import dataclass, field
from pathlib import Path
from typing import BinaryIO, Callable, TextIO

from learn_slot import slot

Failure = slot.Failure
Usage = slot.Usage

COMMANDS = ("backup", "restore", "backup-keygen", "backup-schedule-hint")
CANNOT_DECRYPT = "cannot decrypt: wrong key or damaged file"
FORMAT_VERSION = 1
MIN_KEY_BYTES = 32
KEY_BYTES = 32
DEFAULT_KEY_FILE = "~/.config/learn-ielts/backup.key"
DUMP_DIR = "postgres"
FILES_DIR = "files"
MANIFEST_NAME = "manifest.json"
TEMP_DB_PATTERN = re.compile(r"restore_\d{8}T\d{6}_[0-9a-f]{4}")
MIN_WORK_FREE_BYTES = 5 * 1024**3
DEST_MARGIN_BYTES = 1024**3
QUICK_TIMEOUT_SECONDS = 60
DUMP_TIMEOUT_SECONDS = 3600
GPG_TIMEOUT_SECONDS = 3600
HTTP_TIMEOUT_SECONDS = 60
COUNT_ATTEMPTS = 3
CHUNK_BYTES = 1024 * 1024

KEY_FIGURES = (
    "content.tests",
    "content.sections",
    "content.files",
    "practice.attempts",
    "practice.attempt_grades",
    "learning.error_instances",
    "learning.error_patterns",
    "learning.graded_events",
)
FILES_FIGURE = "files"
LIVE_CHANGED = "(live has changed since the backup)"

COUNT_SQL = (
    "SELECT n.nspname, c.relname, "
    "(xpath('/row/c/text()', query_to_xml(format('SELECT count(*) AS c FROM %I.%I', n.nspname, c.relname), "
    "false, true, '')))[1]::text::bigint "
    "FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace "
    "WHERE c.relkind = 'r' AND n.nspname NOT IN ('pg_catalog', 'information_schema') "
    "AND n.nspname NOT LIKE 'pg_toast%' ORDER BY 1, 2"
)


def real_run_io(cmd, timeout, env=None, stdin=None, stdout=None):
    return subprocess.run(
        cmd,
        stdin=stdin,
        stdout=stdout if stdout is not None else subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=timeout,
        env=env,
        check=False,
    )


def real_http_get(url: str, timeout: float) -> bytes:
    with urllib.request.urlopen(url, timeout=timeout) as response:
        return response.read()


def real_http_download(url: str, timeout: float, sink: BinaryIO) -> None:
    with urllib.request.urlopen(url, timeout=timeout) as response:
        shutil.copyfileobj(response, sink, CHUNK_BYTES)


def gpg_environment(home: str) -> dict[str, str]:
    return {**os.environ, "GNUPGHOME": home}


@contextlib.contextmanager
def gpg_home():
    home = tempfile.mkdtemp(prefix="learn-ielts-gnupg-")
    try:
        yield home
    finally:
        with contextlib.suppress(OSError, subprocess.SubprocessError):
            subprocess.run(
                ["gpgconf", "--kill", "gpg-agent"], env=gpg_environment(home), capture_output=True,
                timeout=QUICK_TIMEOUT_SECONDS, check=False,
            )  # fmt: skip
        shutil.rmtree(home, ignore_errors=True)


def gpg_run(arguments: list[str], key_file: Path, stdout) -> subprocess.CompletedProcess:
    with gpg_home() as home:
        cmd = [
            "gpg", "--batch", "--quiet", "--no-tty", "--pinentry-mode", "loopback",
            "--passphrase-file", str(key_file), *arguments,
        ]  # fmt: skip
        try:
            return subprocess.run(
                cmd, stdout=stdout, stderr=subprocess.PIPE, env=gpg_environment(home),
                timeout=GPG_TIMEOUT_SECONDS, check=False,
            )  # fmt: skip
        except FileNotFoundError:
            raise Failure("gpg is not installed. Install GnuPG, then try again; nothing was backed up.") from None
        except subprocess.TimeoutExpired:
            raise Failure(f"gpg did not finish within {GPG_TIMEOUT_SECONDS} s.") from None


def gpg_encrypt(source: Path, sink: BinaryIO, key_file: Path) -> None:
    done = gpg_run(["--symmetric", "--cipher-algo", "AES256", "--output", "-", str(source)], key_file, sink)
    if done.returncode != 0:
        raise Failure(f"Encryption failed (gpg exit {done.returncode}).")


def gpg_decrypt(source: Path, target: Path, key_file: Path) -> None:
    done = gpg_run(["--decrypt", "--output", str(target), str(source)], key_file, subprocess.DEVNULL)
    if done.returncode != 0:
        raise Failure(CANNOT_DECRYPT)


def utc_now() -> datetime.datetime:
    return datetime.datetime.now(datetime.timezone.utc)


def device_of(path: Path) -> int:
    return os.stat(path).st_dev


@dataclass
class BackupDeps:
    slot: object = field(default_factory=slot.Deps)
    out: TextIO = field(default_factory=lambda: sys.stdout)
    err: TextIO = field(default_factory=lambda: sys.stderr)
    environ: dict[str, str] = field(default_factory=lambda: dict(os.environ))
    root: Path = Path(__file__).resolve().parents[1]
    run_io: Callable = real_run_io
    http_get: Callable[[str, float], bytes] = real_http_get
    http_download: Callable = real_http_download
    encrypt: Callable = gpg_encrypt
    decrypt: Callable = gpg_decrypt
    now: Callable[[], datetime.datetime] = utc_now
    token: Callable[[], str] = lambda: secrets.token_hex(2)
    disk_usage: Callable = shutil.disk_usage
    device_of: Callable[[Path], int] = device_of
    tmp_root: Path | None = None


class Parser(argparse.ArgumentParser):
    def error(self, message: str):
        raise Usage(f"{message}\n{self.format_usage()}")


def make_parser(command: str, *, positional: str | None = None, options: tuple[str, ...] = ()) -> Parser:
    parser = Parser(prog=f"learn.py {command}", add_help=False)
    if positional:
        parser.add_argument(positional)
    parser.add_argument("--slot")
    if "key" in options:
        parser.add_argument("--key-file")
    if "dest" in options:
        parser.add_argument("--dest")
        parser.add_argument("--allow-same-drive", action="store_true")
    if "files" in options:
        parser.add_argument("--files-to")
    return parser


def slot_number(deps: BackupDeps, text: str | None) -> int:
    value = text if text is not None else deps.environ.get("LEARN_IELTS_SLOT", "0")
    if not re.fullmatch(r"[0-9]", value):
        raise Usage(f"The slot must be a number from 0 to 9, got {value!r}.")
    return int(value)


def key_path(deps: BackupDeps, given: str | None) -> Path:
    text = given or deps.environ.get("LEARN_IELTS_BACKUP_KEY_FILE") or DEFAULT_KEY_FILE
    return Path(text).expanduser()


def validate_key_file(path: Path) -> None:
    try:
        info = os.stat(path)
    except FileNotFoundError:
        raise Failure(
            f"Key file {path} does not exist. Run 'python3 scripts/learn.py backup-keygen' first; nothing was done."
        ) from None
    except OSError as problem:
        raise Failure(f"Key file {path} cannot be read: {problem.strerror}.") from None
    if not stat.S_ISREG(info.st_mode):
        raise Failure(f"Key file {path} is not a regular file.")
    if info.st_mode & 0o077:
        raise Failure(
            f"Key file {path} can be read by other users (mode {stat.S_IMODE(info.st_mode):04o}). "
            f"Run 'chmod 600 {path}' and try again."
        )
    if info.st_size < MIN_KEY_BYTES:
        raise Failure(f"Key file {path} is too short ({info.st_size} bytes; at least {MIN_KEY_BYTES} needed).")


def write_new_key(path: Path) -> None:
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    try:
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    except FileExistsError:
        raise Failure(f"Key file {path} already exists. It was not changed.") from None
    with os.fdopen(fd, "wb") as handle:
        handle.write(base64.b64encode(secrets.token_bytes(KEY_BYTES)) + b"\n")


def cmd_keygen(argv: list[str], deps: BackupDeps) -> int:
    args = make_parser("backup-keygen", options=("key",)).parse_args(argv)
    path = key_path(deps, args.key_file)
    write_new_key(path)
    print(f"Key file created: {path}", file=deps.out)
    print(
        "Copy this file to two places that are not this computer (a password manager and a USB stick). "
        "Without the key the backups cannot be opened.",
        file=deps.out,
    )
    return 0


def cmd_schedule_hint(argv: list[str], deps: BackupDeps) -> int:
    args = make_parser("backup-schedule-hint").parse_args(argv)
    number = slot_number(deps, args.slot)
    script = deps.root / "scripts" / "learn.py"
    env = f"LEARN_IELTS_SLOT={number} LEARN_IELTS_BACKUP_DIR=/path/to/backup/drive/folder"
    print(
        f"""Nothing was installed. To run the backup every day at 03:00, copy one of these.

# Option 1: systemd user timer
# File ~/.config/systemd/user/learn-ielts-backup.service
[Service]
Type=oneshot
Environment=LEARN_IELTS_SLOT={number}
Environment=LEARN_IELTS_BACKUP_DIR=/path/to/backup/drive/folder
ExecStart=/usr/bin/python3 {script} backup

# File ~/.config/systemd/user/learn-ielts-backup.timer
[Timer]
OnCalendar=*-*-* 03:00:00
Persistent=true
[Install]
WantedBy=timers.target

# Then run: systemctl --user enable --now learn-ielts-backup.timer

# Option 2: crontab (run 'crontab -e' and add the line)
0 3 * * * {env} python3 {script} backup

Replace /path/to/backup/drive/folder with a folder on another drive. The key is read from
LEARN_IELTS_BACKUP_KEY_FILE (default {DEFAULT_KEY_FILE}).""",
        file=deps.out,
    )
    return 0


def safe_member_path(prefix: str, key: str) -> str:
    parts = key.split("/")
    bad = (
        not key
        or "\0" in key
        or "\\" in key
        or key.startswith("/")
        or any(part in ("", ".", "..") for part in parts)
    )
    if bad:
        raise Failure(f"Object key {key!r} would be written outside the backup folder. It was refused.")
    return f"{prefix}/{key}"


def compare_counts(manifest: dict[str, int], restored: dict[str, int]) -> list[str]:
    problems = []
    for table in sorted(set(manifest) | set(restored)):
        if table not in restored:
            problems.append(f"{table}: missing in the restored database")
        elif table not in manifest:
            problems.append(f"{table}: not in the archive")
        elif manifest[table] != restored[table]:
            problems.append(f"{table}: archive has {manifest[table]} rows, restored has {restored[table]}")
    return problems


def compose(deps: BackupDeps, number: int, args: list[str], timeout: float = QUICK_TIMEOUT_SECONDS, stdin=None, stdout=None):
    if stdin is None and stdout is None:
        return slot.run_compose(number, args, deps.slot, timeout)

    def runner(cmd, limit, env=None):
        return deps.run_io(cmd, limit, env=env, stdin=stdin, stdout=stdout)

    return slot.run_compose(number, args, dataclasses.replace(deps.slot, runner=runner), timeout)


ERROR_LINE_PREFIXES = ("pg_restore: error", "pg_dump: error", "psql: error", "ERROR:")
ROW_CONTEXT = re.compile(r"(line \d+:).*")


def safe_error(stderr: str | None) -> str:
    """Keep only the error lines of a Postgres tool; context lines can carry row data."""
    kept = []
    for line in (stderr or "").splitlines():
        text = line.strip()
        if text.startswith(ERROR_LINE_PREFIXES):
            kept.append(ROW_CONTEXT.sub(r"\1 (row text hidden)", text))
    return " ".join(kept)[-500:] or "no details available"


def psql(deps: BackupDeps, number: int, database: str, sql: str, timeout: float = QUICK_TIMEOUT_SECONDS):
    args = [
        "exec", "-T", "postgres", "psql", "-h", slot.LOOPBACK, "-U", slot.DB_USER, "-d", database,
        "-v", "ON_ERROR_STOP=1", "-tA", "-F", "\t", "-c", sql,
    ]  # fmt: skip
    done = compose(deps, number, args, timeout)
    if done.returncode != 0:
        raise Failure(f"The database command failed: {safe_error(done.stderr)}")
    return done


def table_counts(deps: BackupDeps, number: int, database: str) -> dict[str, int]:
    done = psql(deps, number, database, COUNT_SQL)
    counts = {}
    for line in done.stdout.splitlines():
        if not line.strip():
            continue
        schema, table, count = line.split("\t")
        counts[f"{schema}.{table}"] = int(count)
    return counts


def temp_database_name(deps: BackupDeps) -> str:
    return f"restore_{deps.now():%Y%m%dT%H%M%S}_{deps.token()}"


def create_temporary_database(deps: BackupDeps, number: int, name: str) -> None:
    if not TEMP_DB_PATTERN.fullmatch(name):
        raise Failure(f"Refusing to create a database named {name!r}.")
    psql(deps, number, slot.names(number)["database"], f'CREATE DATABASE "{name}"')


def drop_temporary_database(deps: BackupDeps, number: int, name: str) -> None:
    if not TEMP_DB_PATTERN.fullmatch(name):
        raise Failure(f"Refusing to remove a database named {name!r}: it is not a temporary restore database.")
    psql(deps, number, slot.names(number)["database"], f'DROP DATABASE "{name}"')


def ensure_stack(deps: BackupDeps, number: int) -> None:
    ready = slot.project_runs(number, deps.slot) and slot.postgres_ready(number, deps.slot)
    if not ready:
        raise Failure(
            f"The local stack of slot {number} is not running. "
            f"Run 'python3 infra/local/slot.py up {number}' first; nothing was backed up."
        )


def list_object_keys(deps: BackupDeps, number: int) -> list[str]:
    endpoint, bucket = slot.service_env(number)["S3_ENDPOINT"], slot.names(number)["bucket"]
    keys, token = [], None
    while True:
        query = {"list-type": "2", "encoding-type": "url"}
        if token:
            query["continuation-token"] = token
        url = f"{endpoint}/{bucket}?{urllib.parse.urlencode(query)}"
        try:
            root = ElementTree.fromstring(deps.http_get(url, HTTP_TIMEOUT_SECONDS))
        except (OSError, ElementTree.ParseError) as problem:
            raise Failure(f"The file storage did not answer correctly ({problem}); nothing was backed up.") from None
        fields = {}
        encoded = False
        for element in root.iter():
            tag = element.tag.rsplit("}", 1)[-1]
            if tag == "Key":
                keys.append(element.text or "")
            elif tag == "EncodingType":
                encoded = element.text == "url"
            elif tag in ("IsTruncated", "NextContinuationToken"):
                fields[tag] = element.text
        if encoded:
            keys = [urllib.parse.unquote_plus(key) for key in keys]
        if fields.get("IsTruncated") != "true" or not fields.get("NextContinuationToken"):
            return keys
        token = fields["NextContinuationToken"]


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(CHUNK_BYTES), b""):
            digest.update(chunk)
    return digest.hexdigest()


def download_files(deps: BackupDeps, number: int, work: Path) -> list[dict]:
    endpoint, bucket = slot.service_env(number)["S3_ENDPOINT"], slot.names(number)["bucket"]
    entries = []
    for key in list_object_keys(deps, number):
        member = safe_member_path(f"{FILES_DIR}/{bucket}", key)
        target = work / member
        if not target.resolve().is_relative_to((work / FILES_DIR).resolve()):
            raise Failure(f"Object key {key!r} would be written outside the backup folder. It was refused.")
        target.parent.mkdir(parents=True, exist_ok=True)
        url = f"{endpoint}/{bucket}/{urllib.parse.quote(key, safe='/')}"
        try:
            with open(target, "wb") as sink:
                deps.http_download(url, HTTP_TIMEOUT_SECONDS, sink)
        except OSError as problem:
            raise Failure(f"A stored file could not be read ({problem}); nothing was backed up.") from None
        entries.append({"path": member, "size": target.stat().st_size, "sha256": sha256_file(target)})
    return entries


def dump_database(deps: BackupDeps, number: int, target: Path) -> None:
    database = slot.names(number)["database"]
    args = [
        "exec", "-T", "postgres", "pg_dump", "-Fc", "--no-owner", "--no-acl",
        "-h", slot.LOOPBACK, "-U", slot.DB_USER, "-d", database,
    ]  # fmt: skip
    with open(target, "wb") as sink:
        done = compose(deps, number, args, DUMP_TIMEOUT_SECONDS, stdout=sink)
    if done.returncode != 0:
        raise Failure(f"pg_dump failed: {safe_error(done.stderr)}")


def consistent_dump(deps: BackupDeps, number: int, target: Path) -> tuple[dict[str, int], bool]:
    database = slot.names(number)["database"]
    after: dict[str, int] = {}
    for _ in range(COUNT_ATTEMPTS):
        before = table_counts(deps, number, database)
        dump_database(deps, number, target)
        after = table_counts(deps, number, database)
        if before == after:
            return after, True
    print("Warning: the database changed while it was being copied; row counts may not match the dump.", file=deps.err)
    return after, False


def sanitize(info: tarfile.TarInfo) -> tarfile.TarInfo:
    info.uid = info.gid = 0
    info.uname = info.gname = ""
    info.mode = 0o600
    return info


def build_archive(deps: BackupDeps, number: int, work: Path) -> tuple[Path, dict]:
    database = slot.names(number)["database"]
    dump = work / "dump.bin"
    counts, stable = consistent_dump(deps, number, dump)
    files = download_files(deps, number, work)
    dump_member = f"{DUMP_DIR}/{database}.dump"
    manifest = {
        "format_version": FORMAT_VERSION,
        "created_at": deps.now().strftime("%Y-%m-%dT%H:%M:%SZ"),
        "slot": number,
        "database": database,
        "counts": counts,
        "counts_stable": stable,
        "dump": {"path": dump_member, "size": dump.stat().st_size, "sha256": sha256_file(dump)},
        "files": files,
    }
    tar_path = work / "archive.tar"
    with tarfile.open(tar_path, "w") as tar:
        tar.add(dump, arcname=dump_member, filter=sanitize)
        for entry in files:
            tar.add(work / entry["path"], arcname=entry["path"], filter=sanitize)
        data = json.dumps(manifest, indent=2, sort_keys=True).encode()
        info = sanitize(tarfile.TarInfo(MANIFEST_NAME))
        info.size = len(data)
        tar.addfile(info, io.BytesIO(data))
    return tar_path, manifest


def member_is_allowed(name: str) -> bool:
    if name == MANIFEST_NAME:
        return True
    parts = name.split("/")
    if parts[0] not in (DUMP_DIR, FILES_DIR) or len(parts) < 2:
        return False
    return not any(part in ("", ".", "..") for part in parts) and "\\" not in name and "\0" not in name


def extract_archive(tar_path: Path, out_dir: Path) -> dict:
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    try:
        with tarfile.open(tar_path, "r") as tar:
            for member in tar:
                if not member.isreg() or not member_is_allowed(member.name):
                    raise Failure(f"The archive has an unexpected entry {member.name!r}. It was not opened.")
                target = out_dir / member.name
                if not target.resolve().is_relative_to(out_dir.resolve()):
                    raise Failure(f"The archive has an entry {member.name!r} outside its folder. It was not opened.")
                target.parent.mkdir(parents=True, exist_ok=True)
                source = tar.extractfile(member)
                if source is None:
                    raise Failure(f"The archive entry {member.name!r} cannot be read.")
                with open(target, "wb") as sink:
                    shutil.copyfileobj(source, sink, CHUNK_BYTES)
    except tarfile.TarError as problem:
        raise Failure(f"The archive is damaged: {problem}") from None
    try:
        return json.loads((out_dir / MANIFEST_NAME).read_text())
    except (OSError, ValueError):
        raise Failure("The archive has no readable manifest.") from None


def content_problems(manifest: dict, folder: Path) -> list[str]:
    problems = []
    dump = manifest.get("dump", {})
    dump_path = folder / dump.get("path", "")
    if not dump_path.is_file() or sha256_file(dump_path) != dump.get("sha256"):
        problems.append("the database dump does not match its checksum")
    for entry in manifest.get("files", []):
        path = folder / entry["path"]
        if not path.is_file() or sha256_file(path) != entry["sha256"]:
            problems.append(f"file {entry['path']} does not match its checksum")
    return problems


def open_archive(deps: BackupDeps, archive: Path, key_file: Path, work: Path) -> tuple[dict, Path]:
    work.mkdir(parents=True, exist_ok=True)
    plain = work / "plain.tar"
    deps.decrypt(archive, plain, key_file)
    folder = work / "content"
    manifest = extract_archive(plain, folder)
    plain.unlink()
    problems = content_problems(manifest, folder)
    if problems:
        raise Failure(f"The archive is damaged: {'; '.join(problems)}.")
    return manifest, folder


@contextlib.contextmanager
def work_area(deps: BackupDeps):
    tmp_root = deps.tmp_root or Path(tempfile.gettempdir())
    if deps.disk_usage(str(tmp_root)).free < MIN_WORK_FREE_BYTES:
        raise Failure(f"Less than 5 GB free in {tmp_root}; nothing was backed up. Free some space and try again.")
    work = Path(tempfile.mkdtemp(prefix="learn-ielts-backup-", dir=tmp_root))
    work.chmod(0o700)
    try:
        yield work
    finally:
        shutil.rmtree(work, ignore_errors=True)


def validate_destination(deps: BackupDeps, dest: str | None, allow_same_drive: bool) -> Path:
    if not dest:
        raise Failure("No backup destination. Set LEARN_IELTS_BACKUP_DIR or pass --dest; nothing was backed up.")
    path = Path(dest)
    if not path.is_dir():
        raise Failure(
            f"The backup destination {path} is missing (is the drive connected?). "
            "It is never created for you: nothing was backed up."
        )
    if not os.access(path, os.W_OK):
        raise Failure(f"The backup destination {path} is not writable; nothing was backed up.")
    if deps.device_of(path) == deps.device_of(deps.root):
        if not allow_same_drive:
            raise Failure(
                f"The backup destination {path} is on the same drive as the repository, so one broken drive "
                "loses both. Use another drive; nothing was backed up."
            )
        print("Warning: the destination is on the same drive as the repository. Use this for tests only.", file=deps.out)
    if deps.disk_usage(str(path)).free < DEST_MARGIN_BYTES:
        raise Failure(f"Less than 1 GB free on {path}; nothing was backed up.")
    return path


def link_or_copy(partial: Path, final: Path) -> None:
    try:
        os.link(partial, final)
        return
    except FileExistsError:
        raise Failure(f"{final} already exists. Nothing was overwritten.") from None
    except OSError:
        pass
    try:
        target = os.open(final, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    except FileExistsError:
        raise Failure(f"{final} already exists. Nothing was overwritten.") from None
    try:
        with os.fdopen(target, "wb") as sink, open(partial, "rb") as source:
            shutil.copyfileobj(source, sink)
            sink.flush()
            os.fsync(sink.fileno())
    except BaseException:
        with contextlib.suppress(FileNotFoundError):
            os.unlink(final)
        raise


def write_encrypted(deps: BackupDeps, tar_path: Path, dest: Path, name: str, key_file: Path, work: Path) -> Path:
    final, partial = dest / name, dest / f"{name}.partial"
    needed = tar_path.stat().st_size + DEST_MARGIN_BYTES
    if deps.disk_usage(str(dest)).free < needed:
        raise Failure(f"Not enough free space on {dest}; nothing was backed up.")
    try:
        fd = os.open(partial, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    except FileExistsError:
        raise Failure(f"{partial} already exists. Nothing was changed; remove it by hand if it is old.") from None
    try:
        with os.fdopen(fd, "wb") as sink:
            deps.encrypt(tar_path, sink, key_file)
            sink.flush()
            os.fsync(sink.fileno())
        open_archive(deps, partial, key_file, work / "check")
        link_or_copy(partial, final)
    finally:
        with contextlib.suppress(FileNotFoundError):
            os.unlink(partial)
    return final


def plural(count: int, word: str) -> str:
    return f"{count} {word}{'' if count == 1 else 's'}"


def cmd_backup(argv: list[str], deps: BackupDeps) -> int:
    args = make_parser("backup", options=("key", "dest")).parse_args(argv)
    number = slot_number(deps, args.slot)
    key_file = key_path(deps, args.key_file)
    validate_key_file(key_file)
    dest = validate_destination(deps, args.dest or deps.environ.get("LEARN_IELTS_BACKUP_DIR"), args.allow_same_drive)
    name = f"learn-ielts-s{number}-{deps.now():%Y%m%dT%H%M%SZ}.tar.gpg"
    if (dest / name).exists():
        raise Failure(f"{dest / name} already exists. Nothing was overwritten; wait a second and try again.")
    ensure_stack(deps, number)
    with work_area(deps) as work:
        tar_path, manifest = build_archive(deps, number, work)
        final = write_encrypted(deps, tar_path, dest, name, key_file, work)
    rows = sum(manifest["counts"].values())
    print(f"Backup written: {final} ({final.stat().st_size} bytes).", file=deps.out)
    print(
        f"It holds {plural(rows, 'row')} in {plural(len(manifest['counts']), 'table')} and "
        f"{plural(len(manifest['files']), 'file')}.",
        file=deps.out,
    )
    return 0


def restore_into_temporary(deps: BackupDeps, number: int, folder: Path, manifest: dict, name: str) -> dict[str, int]:
    dump = folder / manifest["dump"]["path"]
    args = [
        "exec", "-T", "postgres", "pg_restore", "--no-owner", "--no-acl", "-h", slot.LOOPBACK,
        "-U", slot.DB_USER, "-d", name,
    ]  # fmt: skip
    with open(dump, "rb") as source:
        done = compose(deps, number, args, DUMP_TIMEOUT_SECONDS, stdin=source)
    if done.returncode != 0:
        raise Failure(f"pg_restore failed for the temporary database {name}: {safe_error(done.stderr)}")
    return table_counts(deps, number, name)


def figure_text(value: int | None) -> str:
    return "-" if value is None else str(value)


def key_figure_lines(archive: dict, restored: dict, live: dict | None) -> list[str]:
    """One line per key figure; only names and numbers, never a row."""
    lines = []
    for name in (*KEY_FIGURES, FILES_FIGURE):
        values = [source.get(name) if source is not None else None for source in (archive, restored, live)]
        line = f"{name}: archive {figure_text(values[0])}, restored {figure_text(values[1])}, live {figure_text(values[2])}"
        if values[2] is not None and values[0] is not None and values[2] != values[0]:
            line += f" {LIVE_CHANGED}"
        lines.append(line)
    return lines


def live_figures(deps: BackupDeps, number: int) -> dict | None:
    try:
        counts = table_counts(deps, number, slot.names(number)["database"])
        counts[FILES_FIGURE] = len(list_object_keys(deps, number))
    except (Failure, OSError, ValueError):
        return None
    return counts


def prepare_files_dir(path: str | None) -> Path | None:
    if path is None:
        return None
    target = Path(path)
    if target.exists() and (not target.is_dir() or any(target.iterdir())):
        raise Failure(f"The folder {target} is not empty; choose an empty or new folder. Nothing was restored.")
    if not target.parent.is_dir():
        raise Failure(f"The parent folder of {target} does not exist. Nothing was restored.")
    return target


def restore_archive(deps: BackupDeps, argv: list[str], verify: bool) -> int:
    if any(item == "--db" or item.startswith("--db=") for item in argv):
        raise Failure("A restore never goes into the live database, so there is no --db option. Nothing was restored.")
    options = ("key",) if verify else ("key", "files")
    args = make_parser("restore", positional="archive", options=options).parse_args(argv)
    number = slot_number(deps, args.slot)
    key_file = key_path(deps, args.key_file)
    validate_key_file(key_file)
    archive = Path(args.archive)
    if not archive.is_file():
        raise Failure(f"The archive {archive} does not exist. Nothing was restored.")
    files_to = prepare_files_dir(None if verify else args.files_to)
    with work_area(deps) as work:
        manifest, folder = open_archive(deps, archive, key_file, work)
        ensure_stack(deps, number)
        name = temp_database_name(deps)
        create_temporary_database(deps, number, name)
        try:
            restored = restore_into_temporary(deps, number, folder, manifest, name)
            problems = compare_counts(manifest["counts"], restored)
            restored_files = sum(1 for p in (folder / FILES_DIR).rglob("*") if p.is_file())
            if files_to is not None and (folder / FILES_DIR).is_dir():
                shutil.copytree(folder / FILES_DIR, files_to / FILES_DIR, dirs_exist_ok=True)
        finally:
            if verify:
                drop_temporary_database(deps, number, name)
    archive_figures = {**manifest["counts"], FILES_FIGURE: len(manifest["files"])}
    live = live_figures(deps, number)
    print(f"Temporary database: {name} (slot {number}).", file=deps.out)
    print(
        f"Tables compared: {len(restored)}. Rows restored: {sum(restored.values())}. "
        f"Files checked: {len(manifest['files'])}.",
        file=deps.out,
    )
    print("Key figures", file=deps.out)
    for line in key_figure_lines(archive_figures, {**restored, FILES_FIGURE: restored_files}, live):
        print(f"  {line}", file=deps.out)
    if problems:
        print("MISMATCH", file=deps.out)
        for problem in problems:
            print(f"  {problem}", file=deps.out)
        return 1
    print("MATCH", file=deps.out)
    if verify:
        print("The temporary database was removed again.", file=deps.out)
    else:
        print(f"The temporary database {name} stays so you can look at it. Remove it by hand when you are done.", file=deps.out)
    return 0


def main(argv: list[str], deps: BackupDeps) -> int:
    command, rest = argv[0], argv[1:]
    try:
        if command == "backup" and rest[:1] == ["verify"]:
            return restore_archive(deps, rest[1:], verify=True)
        handlers = {
            "backup": cmd_backup,
            "restore": lambda items, d: restore_archive(d, items, verify=False),
            "backup-keygen": cmd_keygen,
            "backup-schedule-hint": cmd_schedule_hint,
        }
        return handlers[command](rest, deps)
    except Usage as problem:
        print(str(problem), file=deps.err)
        return 2
    except Failure as problem:
        print(str(problem), file=deps.err)
        return 1
    except OSError as problem:
        where = f" ({problem.filename})" if problem.filename else ""
        outcome = " Nothing was backed up." if command == "backup" and rest[:1] != ["verify"] else ""
        print(f"File error: {problem.strerror or problem}{where}.{outcome}", file=deps.err)
        return 1
