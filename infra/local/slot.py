#!/usr/bin/env python3
"""Start, stop and inspect one isolated local infrastructure stack per slot."""

from __future__ import annotations

import os
import re
import shutil
import http.client
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable, TextIO

COMPOSE_FILE = Path(__file__).resolve().parent / "compose.yaml"

SLOT_COUNT = 10
LOOPBACK = "127.0.0.1"
PORT_BASES = {
    "postgres": 15432,
    "nats": 14222,
    "nats_monitor": 18222,
    "s3": 19090,
    "smtp": 11025,
    "mailpit": 18025,
}
PORT_PURPOSE = {
    "postgres": "Postgres",
    "nats": "NATS client",
    "nats_monitor": "NATS monitoring",
    "s3": "S3Mock",
    "smtp": "Mailpit SMTP",
    "mailpit": "Mailpit web and API",
}
DB_USER = "learn_ielts"
DB_PASSWORD = "learn_ielts_dev"

MIN_FREE_BYTES = 5 * 1024**3
READY_DEADLINE_SECONDS = 120
POLL_INTERVAL_SECONDS = 1.0
DOCKER_TIMEOUT_SECONDS = 600
QUICK_TIMEOUT_SECONDS = 30
HTTP_TIMEOUT_SECONDS = 3
LOG_LINES = 20

PARTS = ("postgres", "nats", "s3", "mailpit")


class Failure(Exception):
    """An expected problem; the message tells the user what happened and what to do."""


class Usage(Exception):
    pass


def parse_slot(text: str) -> int:
    if not re.fullmatch(r"[0-9]", text):
        raise Usage(f"Slot must be a number from 0 to 9, got {text!r}.")
    return int(text)


def ports(slot: int) -> dict[str, int]:
    return {key: base + slot for key, base in PORT_BASES.items()}


def names(slot: int) -> dict[str, str]:
    return {
        "project": f"learn-ielts-s{slot}",
        "database": f"learn_ielts_s{slot}",
        "test_database": f"learn_ielts_s{slot}_test",
        "bucket": f"learn-ielts-s{slot}-uploads",
        "test_bucket": f"learn-ielts-s{slot}-test",
    }


def compose_env(slot: int) -> dict[str, str]:
    p, n = ports(slot), names(slot)
    return {
        "SLOT": str(slot),
        "PG_PORT": str(p["postgres"]),
        "NATS_PORT": str(p["nats"]),
        "NATS_MON_PORT": str(p["nats_monitor"]),
        "S3_PORT": str(p["s3"]),
        "SMTP_PORT": str(p["smtp"]),
        "MAILPIT_PORT": str(p["mailpit"]),
        "DB_NAME": n["database"],
        "TEST_DB_NAME": n["test_database"],
        "S3_BUCKETS": f"{n['bucket']},{n['test_bucket']}",
    }


def service_env(slot: int) -> dict[str, str]:
    p, n = ports(slot), names(slot)
    login = f"postgres://{DB_USER}:{DB_PASSWORD}@{LOOPBACK}:{p['postgres']}"
    return {
        "DATABASE_URL": f"{login}/{n['database']}",
        "TEST_DATABASE_URL": f"{login}/{n['test_database']}",
        "NATS_URL": f"nats://{LOOPBACK}:{p['nats']}",
        "S3_ENDPOINT": f"http://{LOOPBACK}:{p['s3']}",
        "S3_BUCKET": n["bucket"],
        "S3_TEST_BUCKET": n["test_bucket"],
        "SMTP_HOST": LOOPBACK,
        "SMTP_PORT": str(p["smtp"]),
        "MAILPIT_URL": f"http://{LOOPBACK}:{p['mailpit']}",
    }


def health_urls(slot: int) -> dict[str, str]:
    p = ports(slot)
    return {
        "nats": f"http://{LOOPBACK}:{p['nats_monitor']}/healthz",
        "s3": f"http://{LOOPBACK}:{p['s3']}/",
        "mailpit": f"http://{LOOPBACK}:{p['mailpit']}/api/v1/info",
    }


def check_disk(disk_usage: Callable[[str], object]) -> str | None:
    free = disk_usage("/").free  # type: ignore[attr-defined]
    if free >= MIN_FREE_BYTES:
        return None
    return (
        f"Only {int(free / 1024**3 * 100) / 100:.2f} GB free on / but 5 GB are needed. "
        "Free some space and try again; nothing was started."
    )


def port_is_free(port: int) -> bool:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            probe.bind((LOOPBACK, port))
        except OSError:
            return False
    return True


def probe_http(url: str) -> bool:
    try:
        with urllib.request.urlopen(url, timeout=HTTP_TIMEOUT_SECONDS) as response:
            return response.status == 200
    except (urllib.error.URLError, http.client.HTTPException, OSError, ValueError):
        return False


def real_runner(cmd: list[str], timeout: float, env: dict[str, str] | None = None) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, env=env, check=False)


@dataclass
class Deps:
    runner: Callable = real_runner
    disk_usage: Callable = shutil.disk_usage
    port_free: Callable[[int], bool] = port_is_free
    probe_http: Callable[[str], bool] = probe_http
    out: TextIO = field(default_factory=lambda: sys.stdout)
    err: TextIO = field(default_factory=lambda: sys.stderr)
    clock: Callable[[], float] = time.monotonic
    sleep: Callable[[float], None] = time.sleep
    compose_file: Path = COMPOSE_FILE


def run_compose(
    slot: int, args: list[str], deps: Deps, timeout: float = QUICK_TIMEOUT_SECONDS
) -> subprocess.CompletedProcess:
    """The only place that calls Docker. Every call names the project and the compose file."""
    if not deps.compose_file.is_file():
        raise Failure(f"The compose file is missing: {deps.compose_file}. Restore it from Git.")
    cmd = ["docker", "compose", "-p", names(slot)["project"], "-f", str(deps.compose_file), *args]
    env = {**os.environ, **compose_env(slot)}
    try:
        done = deps.runner(cmd, timeout, env=env)
    except FileNotFoundError:
        raise Failure("Docker is not installed. Install Docker, then try again.") from None
    except subprocess.TimeoutExpired:
        raise Failure(f"Docker did not answer within {int(timeout)} s. Check that Docker is healthy.") from None
    if done.returncode != 0 and "Cannot connect to the Docker daemon" in (done.stderr or ""):
        raise Failure("Docker is not running. Start Docker, then try again.")
    return done


def project_runs(slot: int, deps: Deps) -> bool:
    done = run_compose(slot, ["ps", "--status", "running", "-q"], deps)
    return done.returncode == 0 and bool(done.stdout.strip())


def postgres_ready(slot: int, deps: Deps) -> bool:
    command = ["exec", "-T", "postgres", "pg_isready", "-h", LOOPBACK, "-U", DB_USER, "-d", names(slot)["database"]]
    done = run_compose(slot, command, deps)
    return done.returncode == 0


def part_states(slot: int, deps: Deps) -> dict[str, bool]:
    urls = health_urls(slot)
    states = {"postgres": postgres_ready(slot, deps)}
    for part, url in urls.items():
        states[part] = deps.probe_http(url)
    return states


def wait_until_ready(slot: int, deps: Deps) -> None:
    deadline = deps.clock() + READY_DEADLINE_SECONDS
    while True:
        states = part_states(slot, deps)
        if all(states.values()):
            return
        if deps.clock() >= deadline:
            part = next(name for name in PARTS if not states[name])
            logs = run_compose(slot, ["logs", "--tail", str(LOG_LINES), part], deps)
            raise Failure(
                f"{part} is not ready after {READY_DEADLINE_SECONDS} s. Last {LOG_LINES} log lines:\n"
                f"{(logs.stdout or '') + (logs.stderr or '')}"
                f"Run 'python3 infra/local/slot.py down {slot}' and try again."
            )
        deps.sleep(POLL_INTERVAL_SECONDS)


def summary(slot: int) -> str:
    p, n = ports(slot), names(slot)
    rows = [f"Slot {slot} ({n['project']})"]
    rows += [f"  {PORT_PURPOSE[key]:<22} {LOOPBACK}:{port}" for key, port in p.items()]
    rows.append(f"  Databases: {n['database']}, {n['test_database']}")
    rows.append(f"  Buckets:   {n['bucket']}, {n['test_bucket']}")
    rows.append("ready")
    return "\n".join(rows)


def cmd_up(slot: int, deps: Deps) -> None:
    if not deps.compose_file.is_file():
        raise Failure(f"The compose file is missing: {deps.compose_file}. Restore it from Git.")
    problem = check_disk(deps.disk_usage)
    if problem:
        raise Failure(problem)
    if not project_runs(slot, deps):
        for key, port in ports(slot).items():
            if not deps.port_free(port):
                raise Failure(
                    f"Port {port} ({PORT_PURPOSE[key]}) is already in use by another program. "
                    "Stop that program or use another slot; nothing was started."
                )
    print(f"Starting slot {slot} (the first start downloads images)...", file=deps.out)
    done = run_compose(slot, ["up", "-d"], deps, timeout=DOCKER_TIMEOUT_SECONDS)
    if done.returncode != 0:
        raise Failure(f"Docker could not start the stack:\n{done.stderr}")
    wait_until_ready(slot, deps)
    print(summary(slot), file=deps.out)


def cmd_down(slot: int, deps: Deps) -> None:
    done = run_compose(slot, ["down"], deps, timeout=DOCKER_TIMEOUT_SECONDS)
    if done.returncode != 0:
        raise Failure(f"Docker could not stop the stack:\n{done.stderr}")
    print(f"Slot {slot} stopped. Data was kept.", file=deps.out)


def cmd_status(slot: int, deps: Deps) -> None:
    states = part_states(slot, deps)
    p = ports(slot)
    shown = {"postgres": p["postgres"], "nats": p["nats_monitor"], "s3": p["s3"], "mailpit": p["mailpit"]}
    for part in PARTS:
        print(f"{part:<10} {'up' if states[part] else 'down':<5} {LOOPBACK}:{shown[part]}", file=deps.out)
    if not all(states.values()):
        raise Failure(f"Slot {slot} is not fully up. Run 'python3 infra/local/slot.py up {slot}'.")


def cmd_env(slot: int, deps: Deps) -> None:
    for key, value in service_env(slot).items():
        print(f"{key}={value}", file=deps.out)


COMMANDS = {"up": cmd_up, "down": cmd_down, "status": cmd_status, "env": cmd_env}


def main(argv: list[str], deps: Deps | None = None) -> int:
    deps = deps or Deps()
    try:
        if len(argv) != 2 or argv[0] not in COMMANDS:
            raise Usage(f"Usage: slot.py {{{'|'.join(COMMANDS)}}} <slot 0 to 9>")
        slot = parse_slot(argv[1])
        COMMANDS[argv[0]](slot, deps)
    except Usage as problem:
        print(str(problem), file=deps.err)
        return 2
    except Failure as problem:
        print(str(problem), file=deps.err)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
