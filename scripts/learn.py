#!/usr/bin/env python3
"""Short commands for local work: start everything, check everything, seed data, back up."""

from __future__ import annotations

import dataclasses
import io
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.parse
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable, TextIO

sys.path.insert(0, str(Path(__file__).resolve().parent))

import learn_accept  # noqa: E402
import learn_backup  # noqa: E402
import learn_lessons  # noqa: E402
import learn_sample_test  # noqa: E402
import learn_samples  # noqa: E402
import learn_suggestions  # noqa: E402
from learn_slot import slot  # noqa: E402

Failure = slot.Failure
Usage = slot.Usage

ROOT = Path(__file__).resolve().parents[1]
LOOPBACK = slot.LOOPBACK
SEED_FILE = ROOT / "tests" / "fixtures" / "seed-users.json"
DOCKER_TEST_LOCK = "/tmp/learn-ielts-docker-tests.lock"

DEV_SLOTS = range(8)
SERVICES = ("gateway", "identity", "content", "practice", "learning", "ai-media")
APP_PORT_BASES = {
    "gateway": 8080,
    "identity": 8081,
    "content": 8082,
    "practice": 8083,
    "learning": 8084,
    "ai-media": 8085,
    "web": 5173,
}
URL_NAMES = {
    "gateway": "GATEWAY_URL",
    "identity": "IDENTITY_URL",
    "content": "CONTENT_URL",
    "practice": "PRACTICE_URL",
    "learning": "LEARNING_URL",
    "ai-media": "AI_MEDIA_URL",
    "web": "WEB_URL",
}
PORT_STEP = 100

BUILD_TIMEOUT_SECONDS = 1800
HOOKS_TIMEOUT_SECONDS = 60
READY_DEADLINE_SECONDS = 60
POLL_INTERVAL_SECONDS = 0.5
MONITOR_INTERVAL_SECONDS = 1.0
STOP_GRACE_SECONDS = 10
E2E_START_SECONDS = BUILD_TIMEOUT_SECONDS + READY_DEADLINE_SECONDS
E2E_TIMEOUT_SECONDS = 1200
# `dev` needs up to STOP_GRACE_SECONDS to stop its own children, so it gets twice that before a kill.
E2E_STOP_GRACE_SECONDS = 2 * STOP_GRACE_SECONDS
READY_LINE = "ready (press Ctrl+C to stop)"
INTERRUPTED_EXIT = 130
TIMED_OUT_EXIT = 124
STEP_TIMEOUT_SECONDS = {"rust": 3600, "web": 900, "scripts": 900, "infra": 1800}

CHECK_STEPS: dict[str, list[list[str]]] = {
    "rust": [
        ["cargo", "fmt", "--check"],
        ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
        ["cargo", "test", "--workspace"],
    ],
    "web": [
        ["pnpm", "format:check"],
        ["pnpm", "lint"],
        ["pnpm", "typecheck"],
        ["pnpm", "test"],
    ],
    "scripts": [["python3", "-m", "unittest", "discover", "-s", "scripts/tests"]],
    "infra": [
        [
            "flock",
            DOCKER_TEST_LOCK,
            "python3",
            "-m",
            "unittest",
            "discover",
            "-s",
            "infra/local/tests",
            "-t",
            ".",
        ]
    ],
}
NEEDS_STACK = {("cargo", "test")}
DROP_AUTO = {"scripts", "infra"}

SEED_LABEL = "AI composed"
SEED_FIELDS = ("key", "email", "display_name", "role", "locale")
SEED_ROLES = ("learner", "admin")

USAGE = """Usage: python3 scripts/learn.py <command>
  dev                     start the stack, the five services and the web app of your slot
  stop                    stop the stack of your slot (data is kept)
  status                  show what is up on your slot
  env                     print the variables and URLs of your slot
  check [rust|web|scripts|infra]   run the checks (all of them when no part is given)
  seed                    check the test accounts (storing them comes with the identity service)
  e2e [playwright args]   start the stack, run the end-to-end tests (API and Chrome), stop the stack
  hooks                   install the pre-push hook (no push to main, no forced push)
  accept <step>           slice 1 acceptance kit: check, profiles, import, measure, auto, record, report
  backup                  [--slot N] [--dest DIR] [--key-file FILE] [--allow-same-drive]
  backup verify ARCHIVE   [--slot N] [--key-file FILE]
  restore ARCHIVE         [--slot N] [--key-file FILE] [--files-to DIR]
  backup-keygen           [--key-file FILE]
  backup-schedule-hint    [--slot N]
  suggestions             [--slot N] [--email ADDRESS] [--include-test-accounts]
                          how often the suggested cause of a mistake was accepted
  samples                 [--slot N] load the sample dictionary into the sources that have no import
  lessons                 [--slot N] [--batch NAME] load content/grammar and publish the checked lessons
                          (batch slice-4 when none is named)
  sample-test             --email ADDRESS [--slot N] put the AI-written Listening test into the library
                          of one local account (a second run adds a second copy)
The slot comes from LEARN_IELTS_SLOT (default 0)."""


def app_ports(number: int) -> dict[str, int]:
    return {name: base + PORT_STEP * number for name, base in APP_PORT_BASES.items()}


def real_run_step(cmd: list[str], timeout: float, env: dict[str, str]) -> int:
    return subprocess.run(cmd, cwd=ROOT, env=env, timeout=timeout, check=False).returncode


class RealChild:
    """A process started in its own group, so its helpers die with it."""

    def __init__(self, process: subprocess.Popen):
        self.process = process
        self.pid = process.pid

    def poll(self):
        return self.process.poll()

    def _signal(self, number: int) -> None:
        try:
            os.killpg(self.pid, number)
        except (ProcessLookupError, PermissionError):
            pass

    def terminate(self) -> None:
        self._signal(signal.SIGTERM)

    def kill(self) -> None:
        self._signal(signal.SIGKILL)

    def wait(self, timeout: float):
        try:
            return self.process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            return None


def real_spawn(cmd: list[str], env: dict[str, str], cwd: Path, log_path: Path) -> RealChild:
    with open(log_path, "ab") as log:
        process = subprocess.Popen(
            cmd, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
            start_new_session=True,
        )
    return RealChild(process)


@dataclass
class Deps:
    runner: Callable = slot.real_runner
    disk_usage: Callable = shutil.disk_usage
    port_free: Callable[[int], bool] = slot.port_is_free
    probe_http: Callable[[str], bool] = slot.probe_http
    out: TextIO = field(default_factory=lambda: sys.stdout)
    err: TextIO = field(default_factory=lambda: sys.stderr)
    clock: Callable[[], float] = time.monotonic
    sleep: Callable[[float], None] = time.sleep
    run_step: Callable[[list[str], float, dict[str, str]], int] = real_run_step
    spawn: Callable = real_spawn
    environ: dict[str, str] = field(default_factory=lambda: dict(os.environ))
    root: Path = ROOT
    log_dir: Path | None = None
    backup: learn_backup.BackupDeps | None = None
    accept: learn_accept.AcceptDeps | None = None

    def slot_deps(self):
        return slot.Deps(
            runner=self.runner,
            disk_usage=self.disk_usage,
            port_free=self.port_free,
            probe_http=self.probe_http,
            out=self.out,
            err=self.err,
            clock=self.clock,
            sleep=self.sleep,
        )

    def backup_deps(self) -> learn_backup.BackupDeps:
        if self.backup is not None:
            return self.backup
        return learn_backup.BackupDeps(
            slot=self.slot_deps(), out=self.out, err=self.err, environ=self.environ, root=self.root
        )

    def accept_deps(self) -> learn_accept.AcceptDeps:
        if self.accept is not None:
            return self.accept
        return learn_accept.AcceptDeps(
            environ=self.environ, out=self.out, err=self.err, clock=self.clock, sleep=self.sleep, root=self.root
        )


def slot_from_environment(deps: Deps, allowed: range | None) -> int:
    text = deps.environ.get("LEARN_IELTS_SLOT", "0")
    number = slot.parse_slot(text) if re.fullmatch(r"[0-9]", text) else None
    if number is None or (allowed is not None and number not in allowed):
        limit = "0 to 7" if allowed is DEV_SLOTS else "0 to 9"
        raise Usage(
            f"LEARN_IELTS_SLOT must be a number from {limit}, got {text!r}. "
            "Slots 8 and 9 belong to the Docker tests."
        )
    return number


def run_slot(command: str, number: int, deps: Deps) -> int:
    return slot.main([command, str(number)], deps.slot_deps())


def cmd_stop(deps: Deps) -> int:
    return run_slot("down", slot_from_environment(deps, None), deps)


def probe_url(name: str, port: int) -> str:
    # The gateway answers `/health` before it has identity's keys; signed-in calls fail until `/ready`.
    suffix = {"web": "", "gateway": "ready"}.get(name, "health")
    return f"http://{LOOPBACK}:{port}/{suffix}"


def cmd_status(deps: Deps) -> int:
    number = slot_from_environment(deps, None)
    code = run_slot("status", number, deps)
    for name, port in app_ports(number).items():
        state = "up" if deps.probe_http(probe_url(name, port)) else "down"
        print(f"{name:<10} {state:<5} {LOOPBACK}:{port}", file=deps.out)
    return code


def cmd_env(deps: Deps) -> int:
    number = slot_from_environment(deps, None)
    code = run_slot("env", number, deps)
    for name, port in app_ports(number).items():
        print(f"{URL_NAMES[name]}=http://{LOOPBACK}:{port}", file=deps.out)
    return code


def service_urls(number: int) -> dict[str, str]:
    """`GATEWAY_URL`, `IDENTITY_URL`, ... of the slot: where every app of the slot listens."""
    return {URL_NAMES[name]: f"http://{LOOPBACK}:{port}" for name, port in app_ports(number).items()}


def service_environment(number: int, environ: dict[str, str]) -> dict[str, str]:
    hidden = {"LEARN_IELTS_AUTO", *learn_accept.AI_VARIABLES}
    env = {key: value for key, value in environ.items() if key not in hidden}
    env.update(slot.service_env(number))
    env.update(service_urls(number))
    return env


# Services that own a Postgres schema and the account of the same name (the gateway has none).
DATABASE_ACCOUNTS = {
    "identity": "identity",
    "content": "content",
    "practice": "practice",
    "learning": "learning",
    "ai-media": "ai_media",
}


def service_database_environment(name: str, base_env: dict[str, str]) -> dict[str, str]:
    """The service's own database URL, and the slot's administrator URL so it can make its account."""
    account = DATABASE_ACCOUNTS.get(name)
    admin_url = base_env.get("DATABASE_URL")
    if account is None or not admin_url:
        return {}
    parts = urllib.parse.urlsplit(admin_url)
    return {
        "DATABASE_ADMIN_URL": admin_url,
        "DATABASE_URL": f"postgres://{account}:{account}_dev@{parts.hostname}:{parts.port}{parts.path}",
    }


def binary_path(name: str, deps: Deps) -> Path:
    target = Path(deps.environ.get("CARGO_TARGET_DIR") or deps.root / "target")
    return target / "debug" / name


def web_command(port: int) -> list[str]:
    return [
        "pnpm", "--filter", "@learn-ielts/web", "exec", "vite",
        "--host", LOOPBACK, "--port", str(port), "--strictPort",
    ]  # fmt: skip


def stop_children(children: list[tuple[str, object]], deps: Deps, grace: float = STOP_GRACE_SECONDS) -> None:
    for _, child in children:
        if child.poll() is None:
            child.terminate()
    deadline = deps.clock() + grace
    for _, child in children:
        if child.poll() is None:
            child.wait(max(deadline - deps.clock(), 0.1))
        if child.poll() is None:
            child.kill()
            child.wait(STOP_GRACE_SECONDS)


def log_text(path: Path) -> str:
    try:
        return path.read_text(errors="replace")
    except OSError:
        return ""


def log_tail(path: Path, lines: int = 15) -> str:
    return "\n".join(log_text(path).splitlines()[-lines:])


def wait_for_apps(targets: dict[str, str], children: list, logs: dict[str, Path], deps: Deps) -> None:
    deadline = deps.clock() + READY_DEADLINE_SECONDS
    pending = dict(targets)
    while True:
        for name, child in children:
            if child.poll() is not None:
                raise Failure(f"{name} stopped while starting. Its log:\n{log_tail(logs[name])}")
        pending = {name: url for name, url in pending.items() if not deps.probe_http(url)}
        if not pending:
            return
        if deps.clock() >= deadline:
            names = ", ".join(pending)
            raise Failure(
                f"{names} did not answer within {READY_DEADLINE_SECONDS} s. "
                f"Logs are in {next(iter(logs.values())).parent}."
            )
        deps.sleep(POLL_INTERVAL_SECONDS)


def watch_children(children: list, deps: Deps) -> int:
    while True:
        for name, child in children:
            if child.poll() is not None:
                print(f"{name} stopped by itself. Stopping everything else.", file=deps.err)
                return 1
        deps.sleep(MONITOR_INTERVAL_SECONDS)


def cmd_dev(deps: Deps) -> int:
    number = slot_from_environment(deps, DEV_SLOTS)
    ports = app_ports(number)
    for name, port in ports.items():
        if name in SERVICES or name == "web":
            if not deps.port_free(port):
                raise Failure(
                    f"Port {port} ({name}) is already in use by another program. "
                    "Stop that program or use another slot; nothing was started."
                )
    print(f"Starting the local stack of slot {number}...", file=deps.out)
    quiet = io.StringIO()
    code = slot.main(["up", str(number)], dataclasses.replace(deps, out=quiet, err=quiet).slot_deps())
    if code != 0:
        print(quiet.getvalue().strip(), file=deps.err)
        return code
    print("Building the services (the first build takes a while)...", file=deps.out)
    build = ["cargo", "build", "--manifest-path", str(deps.root / "Cargo.toml")]
    for name in SERVICES:
        build += ["-p", name]
    try:
        built = deps.runner(build, BUILD_TIMEOUT_SECONDS, env=dict(deps.environ))
    except FileNotFoundError:
        raise Failure("cargo is not installed. Install the Rust toolchain, then try again.") from None
    except subprocess.TimeoutExpired:
        raise Failure(f"The build took longer than {BUILD_TIMEOUT_SECONDS} s. Run 'cargo build' by hand.") from None
    if built.returncode != 0:
        raise Failure(f"The build failed:\n{(built.stderr or '')[-2000:]}")
    log_dir = deps.log_dir or Path(tempfile.mkdtemp(prefix=f"learn-ielts-dev-s{number}-"))
    base_env = service_environment(number, deps.environ)
    children: list[tuple[str, object]] = []
    logs: dict[str, Path] = {}
    targets: dict[str, str] = {}
    try:
        for name in SERVICES:
            env = {**base_env, **service_database_environment(name, base_env), "BIND_ADDR": f"{LOOPBACK}:{ports[name]}"}
            if name == "ai-media":
                env.update({key: deps.environ[key] for key in learn_accept.AI_VARIABLES if key in deps.environ})
            logs[name] = log_dir / f"{name}.log"
            children.append((name, deps.spawn([str(binary_path(name, deps))], env, deps.root, logs[name])))
            targets[name] = probe_url(name, ports[name])
        logs["web"] = log_dir / "web.log"
        children.append(("web", deps.spawn(web_command(ports["web"]), base_env, deps.root, logs["web"])))
        targets["web"] = probe_url("web", ports["web"])
        wait_for_apps(targets, children, logs, deps)
        print(f"Slot {number}:", file=deps.out)
        for name, port in ports.items():
            note = "" if name in targets else "  (no service yet)"
            print(f"  {name:<10} http://{LOOPBACK}:{port}{note}", file=deps.out)
        print(f"Logs: {log_dir}", file=deps.out)
        print("ready (press Ctrl+C to stop)", file=deps.out)
        return watch_children(children, deps)
    except KeyboardInterrupt:
        print("Stopping...", file=deps.out)
        return 0
    finally:
        stop_children(children, deps)


def wait_for_ready_line(child: object, log_path: Path, deps: Deps) -> None:
    deadline = deps.clock() + E2E_START_SECONDS
    while True:
        if READY_LINE in log_text(log_path):
            return
        if child.poll() is not None:
            raise Failure(f"The stack stopped while starting. Its log:\n{log_tail(log_path)}")
        if deps.clock() >= deadline:
            raise Failure(
                f"The stack did not become ready within {E2E_START_SECONDS} s. Its log:\n{log_tail(log_path)}"
            )
        deps.sleep(POLL_INTERVAL_SECONDS)


def e2e_environment(number: int, deps: Deps) -> dict[str, str]:
    """The Playwright step's environment: the slot, and what the specs need to seed the AI-written test."""
    env = service_environment(number, deps.environ)
    env["CONTENT_SEED_BIN"] = str(binary_path("content-seed", deps))
    env["CONTENT_DATABASE_URL"] = service_database_environment("content", env).get("DATABASE_URL", "")
    return env


def load_samples(number: int, deps: Deps) -> int:
    """The sample dictionary of a running slot, loaded as the `learning` service's own account."""
    env = service_environment(number, deps.environ)
    env.update(service_database_environment("learning", env))
    try:
        learn_samples.load(
            deps.backup_deps(),
            number,
            deps.runner,
            binary_path("learning-dictionary", deps),
            env,
            deps.root / "tests" / "fixtures" / "dictionary",
        )
    except Failure as problem:
        print(str(problem), file=deps.err)
        return 1
    return 0


def cmd_samples(arguments: list[str], deps: Deps) -> int:
    return load_samples(learn_samples.slot_of(arguments, deps.backup_deps()), deps)


def load_lessons(number: int, deps: Deps, batch: str = learn_lessons.DEFAULT_BATCH) -> int:
    """The grammar lessons of a running slot, released as the `learning` service's own account."""
    env = service_environment(number, deps.environ)
    env.update(service_database_environment("learning", env))
    try:
        learn_lessons.release(
            deps.backup_deps(),
            number,
            deps.runner,
            binary_path("learning-grammar", deps),
            env,
            deps.root / "content" / "grammar",
            batch,
        )
    except Failure as problem:
        print(str(problem), file=deps.err)
        return 1
    return 0


def cmd_lessons(arguments: list[str], deps: Deps) -> int:
    number, batch = learn_lessons.parse(arguments, deps.backup_deps())
    return load_lessons(number, deps, batch)


def cmd_sample_test(arguments: list[str], deps: Deps) -> int:
    number, email = learn_sample_test.parse(arguments, deps.backup_deps())
    user_id = learn_sample_test.find_user(deps.backup_deps(), number, email)
    env = service_environment(number, deps.environ)
    env.update(service_database_environment("content", env))
    learn_sample_test.seed(
        deps.backup_deps(),
        deps.runner,
        binary_path("content-seed", deps),
        env,
        deps.root / "tests" / "fixtures",
        user_id,
    )
    return 0


def cmd_e2e(arguments: list[str], deps: Deps) -> int:
    number = slot_from_environment(deps, DEV_SLOTS)
    log_dir = deps.log_dir or Path(tempfile.mkdtemp(prefix=f"learn-ielts-e2e-s{number}-"))
    log_path = log_dir / "e2e-dev.log"
    dev_env = {**deps.environ, "LEARN_IELTS_SLOT": str(number)}
    print(f"Starting the stack of slot {number} for the end-to-end tests...", file=deps.out)
    child = deps.spawn([sys.executable, str(deps.root / "scripts" / "learn.py"), "dev"], dev_env, deps.root, log_path)
    try:
        wait_for_ready_line(child, log_path, deps)
        for load in (load_samples, load_lessons):
            loaded = load(number, deps)
            if loaded != 0:
                return loaded
        command = ["pnpm", "--filter", "@learn-ielts/e2e", "e2e", *arguments]
        print(f"Running: {' '.join(command)}", file=deps.out)
        try:
            return deps.run_step(command, E2E_TIMEOUT_SECONDS, e2e_environment(number, deps))
        except subprocess.TimeoutExpired:
            print(f"The end-to-end tests ran longer than {E2E_TIMEOUT_SECONDS} s and were stopped.", file=deps.err)
            return TIMED_OUT_EXIT
        except FileNotFoundError as problem:
            print(f"program not found: {problem.filename}", file=deps.err)
            return 127
    except KeyboardInterrupt:
        print("Interrupted. Stopping the stack...", file=deps.err)
        return INTERRUPTED_EXIT
    finally:
        stop_children([("dev", child)], deps, E2E_STOP_GRACE_SECONDS)
        print(f"Stack stopped. Logs: {log_dir}", file=deps.out)


def check_parts(arguments: list[str]) -> list[str]:
    if not arguments:
        return list(CHECK_STEPS)
    if len(arguments) > 1 or arguments[0] not in CHECK_STEPS:
        raise Usage(f"Unknown check part. Use one of: {', '.join(CHECK_STEPS)} (or none for all).")
    return [arguments[0]]


def run_one_step(part: str, cmd: list[str], number: int | None, deps: Deps) -> tuple[int, str]:
    env = dict(deps.environ)
    if part in DROP_AUTO:
        env.pop("LEARN_IELTS_AUTO", None)
    if tuple(cmd[:2]) in NEEDS_STACK and number is not None:
        quiet = io.StringIO()
        stack_deps = dataclasses.replace(deps, out=quiet, err=quiet)
        if run_slot("up", number, stack_deps) != 0:
            return 1, f"the local stack could not start, so this step was not run: {quiet.getvalue().strip()}"
        wanted = ("TEST_DATABASE_URL", "NATS_URL", "S3_ENDPOINT", "S3_TEST_BUCKET")
        env.update({key: value for key, value in slot.service_env(number).items() if key in wanted})
    try:
        return deps.run_step(cmd, STEP_TIMEOUT_SECONDS[part], env), ""
    except subprocess.TimeoutExpired:
        return 124, f"timed out after {STEP_TIMEOUT_SECONDS[part]} s"
    except FileNotFoundError as problem:
        return 127, f"program not found: {problem.filename}"


def cmd_check(arguments: list[str], deps: Deps) -> int:
    parts = check_parts(arguments)
    number = slot_from_environment(deps, DEV_SLOTS) if "rust" in parts else None
    results: list[tuple[str, int, str]] = []
    for part in parts:
        for cmd in CHECK_STEPS[part]:
            text = " ".join(cmd)
            print(f"\n==> [{part}] {text}", file=deps.out)
            code, note = run_one_step(part, cmd, number, deps)
            if note:
                print(note, file=deps.out)
            print(f"<== exit {code}", file=deps.out)
            results.append((text, code, note))
    print("\nSummary", file=deps.out)
    for text, code, _ in results:
        print(f"  {'ok  ' if code == 0 else 'FAIL'} exit {code:<3} {text}", file=deps.out)
    failed = [text for text, code, _ in results if code != 0]
    if failed:
        print(f"{len(failed)} of {len(results)} steps failed.", file=deps.out)
        return 1
    return 0


def validate_seed(data: object) -> list[dict]:
    if not isinstance(data, dict) or data.get("label") != SEED_LABEL:
        raise Failure(f"The seed file must have the label {SEED_LABEL!r}.")
    accounts = data.get("accounts")
    if not isinstance(accounts, list) or len(accounts) != 3:
        raise Failure("The seed file must define exactly three accounts.")
    for account in accounts:
        if not isinstance(account, dict) or any(not isinstance(account.get(f), str) or not account[f] for f in SEED_FIELDS):
            raise Failure(f"Every seed account needs these text fields: {', '.join(SEED_FIELDS)}.")
        if account["role"] not in SEED_ROLES:
            raise Failure(f"Seed account {account['key']} has an unknown role.")
        if not re.fullmatch(r"[^@\s]+@[^@\s]+\.test", account["email"]):
            raise Failure(f"Seed account {account['key']} must use an email on the .test domain.")
    for field_name in ("key", "email"):
        values = [account[field_name] for account in accounts]
        if len(set(values)) != len(values):
            raise Failure(f"Seed accounts must have a unique {field_name}.")
    roles = sorted(account["role"] for account in accounts)
    if roles != ["admin", "learner", "learner"]:
        raise Failure("The seed file needs two learners and one separate admin.")
    return accounts


def seed_step_check_file(accounts: list[dict], context: dict) -> str:
    return f"Accounts defined: {len(accounts)}. Stored: 0."


SEED_STEPS: list[tuple[str, Callable[[list[dict], dict], str]]] = [("check the file", seed_step_check_file)]
SEED_NOTE = "The identity service does not exist yet; its task adds a step here."


def cmd_seed(deps: Deps) -> int:
    number = slot_from_environment(deps, DEV_SLOTS)
    database_url = deps.environ.get("DATABASE_URL") or slot.service_env(number)["DATABASE_URL"]
    if urllib.parse.urlparse(database_url).hostname != LOOPBACK:
        raise Failure(f"The database is not on {LOOPBACK}. Seed data only goes to a local database; nothing was stored.")
    try:
        data = json.loads(SEED_FILE.read_text())
    except (OSError, ValueError) as problem:
        raise Failure(f"The seed file {SEED_FILE} cannot be read: {problem}") from None
    accounts = validate_seed(data)
    context = {"database_url": database_url, "slot": number}
    results = [step(accounts, context) for _, step in SEED_STEPS]
    print(f"{results[-1]} {SEED_NOTE}", file=deps.out)
    return 0


def cmd_hooks(deps: Deps) -> int:
    command = [sys.executable, str(deps.root / "scripts" / "install_hooks.py")]
    return deps.run_step(command, HOOKS_TIMEOUT_SECONDS, dict(deps.environ))


def dispatch(argv: list[str], deps: Deps) -> int:
    if not argv:
        raise Usage(USAGE)
    command, rest = argv[0], argv[1:]
    if command in ("dev", "stop", "status", "env", "seed", "hooks") and rest:
        raise Usage(f"'{command}' takes no arguments.\n{USAGE}")
    simple = {"dev": cmd_dev, "stop": cmd_stop, "status": cmd_status, "env": cmd_env, "seed": cmd_seed, "hooks": cmd_hooks}
    if command in simple:
        return simple[command](deps)
    if command == "check":
        return cmd_check(rest, deps)
    if command == "e2e":
        return cmd_e2e(rest, deps)
    if command in learn_samples.COMMANDS:
        return cmd_samples(rest, deps)
    if command in learn_lessons.COMMANDS:
        return cmd_lessons(rest, deps)
    if command in learn_sample_test.COMMANDS:
        return cmd_sample_test(rest, deps)
    if command in learn_accept.COMMANDS:
        return learn_accept.main(argv, deps.accept_deps())
    if command in learn_backup.COMMANDS:
        return learn_backup.main(argv, deps.backup_deps())
    if command in learn_suggestions.COMMANDS:
        return learn_suggestions.main(rest, deps.backup_deps())
    raise Usage(f"Unknown command {command!r}.\n{USAGE}")


def main(argv: list[str], deps: Deps | None = None) -> int:
    deps = deps or Deps()
    try:
        return dispatch(argv, deps)
    except Usage as problem:
        print(str(problem), file=deps.err)
        return 2
    except Failure as problem:
        print(str(problem), file=deps.err)
        return 1


def raise_interrupt(_number: int, _frame: object) -> None:
    raise KeyboardInterrupt


if __name__ == "__main__":
    sys.stdout.reconfigure(line_buffering=True)
    signal.signal(signal.SIGINT, raise_interrupt)
    signal.signal(signal.SIGTERM, raise_interrupt)
    sys.exit(main(sys.argv[1:]))
