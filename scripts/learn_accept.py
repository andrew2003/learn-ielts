"""Acceptance kit for slice 1: measures the seven criteria and prints one table with real numbers.

Every step is free except `import --live`, which drives the real book import and may spend money.
Files of a run keep only question numbers, parts, short answers, evidence times and flags: never a
prompt, an evidence sentence, a page image or a key.
"""

from __future__ import annotations

import datetime
import hashlib
import http.client
import json
import math
import os
import re
import statistics
import subprocess
import sys
import time
import urllib.parse
import uuid
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable, TextIO

from learn_slot import slot

Failure = slot.Failure
Usage = slot.Usage

COMMANDS = ("accept",)
STEPS = ("check", "profiles", "import", "measure", "auto", "record", "report")

AI_VARIABLES = (
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_BASE_URL",
    "OPENAI_API_KEY",
    "AI_MEDIA_MODE",
    "AI_PROFILES_FILE",
    "WHISPER_COMMAND",
    "WHISPER_MODELS_DIR",
    "FILE_SANDBOX_IMAGE",
    "SANDBOX_DOCKER",
)

USAGE = """Usage: python3 scripts/learn.py accept <step>
  check                               what is ready for the live import and what is missing (free)
  profiles --model <id>               write the AI profiles with your model id (free)
  import --live [--again]             drive the real import of Test 1 (PAID: calls the AI)
  measure                             read the preview after your fixes and score criteria 1 to 3 (free)
  auto [--only 4,5,6,7]               run the existing tests for criteria 4 to 7 (free)
  record <1..7|cost> <pass|fail|text> [--value TEXT]   store your own judgment (free)
  report                              print the table of the seven criteria (free)"""

SAMPLE_PDF_DIR = ("samples", "pdf")
SAMPLE_AUDIO_DIR = ("samples", "audio")
PROFILES_EXAMPLE = ("services", "ai-media", "config", "ai-profiles.example.json")
SCORING_CASES = ("services", "practice", "tests", "data", "scoring_cases.json")
MODEL_PLACEHOLDER = "choose-a-model"
MODEL_ID = re.compile(r"[A-Za-z0-9._:-]{1,80}")
DEFAULT_SANDBOX_IMAGE = "learn-ielts/file-sandbox:1"
WHISPER_MODEL_NAME = "medium.en"

MIN_LABELS = 20
MIN_LABELS_PER_PART = 5
MAX_LABELS = 200
HIT_WINDOW_MS = 2000
HIT_TARGET = 0.90
QUESTIONS_PER_PART = 10
PARTS = (1, 2, 3, 4)
EVIDENCE_MOVE_MS = 500
MIN_SCORING_CASES = 40

POLL_SECONDS = 2.0
DETECT_DEADLINE_SECONDS = 20 * 60
PREVIEW_DEADLINE_SECONDS = 60 * 60
OTP_WAIT_SECONDS = 60
MAIL_DEADLINE_SECONDS = 15.0
MAIL_POLL_SECONDS = 0.25
HTTP_TIMEOUT_SECONDS = 120
TRANSIENT_STATUSES = (502, 503, 504)
WRITE_ATTEMPTS = 3
REFRESH_COOKIE = "ielts_rt"
AUTH_PREFIX = "/api/v1/auth/"
REFRESH_PATH = "/api/v1/auth/refresh"
CARGO_TIMEOUT_SECONDS = 3600
E2E_TIMEOUT_SECONDS = 3600
GIT_TIMEOUT_SECONDS = 60
DOCKER_TEST_LOCK = "/tmp/learn-ielts-docker-tests.lock"
SCORING_COMMAND = ["cargo", "test", "-p", "practice", "--test", "t1_54_scoring"]

CRITERIA = {
    1: "Test 1 Listening imported, all 40 questions, checked against the book",
    2: "After preview all 40 answers right (count of hand fixes shown)",
    3: "Evidence marks within 2 s of the hand marks on at least 90% of marked questions",
    4: "Whole exam finished; a network cut loses no answer",
    5: "Grading: spelling, variants, word limit, either order",
    6: "User A cannot see the private test of user B",
    7: "Whole flow green with one command on a clean machine",
}
E2E_NOTE = "measured on the AI-written test, not on the book"
NETWORK_CUT_TITLES = (
    "f02_r09_network_cut_at_30s_loses_no_answer",
    "f02_r10_closed_tab_keeps_the_answers",
    "f02_r10_second_device_takes_over_without_losing_answers",
)
FULL_FLOW_TITLE = "f01_r03_f02_r03_signed_in_learner_takes_the_seeded_test_and_sees_the_result"
KNOWN_OPEN_TITLES = ("f02_r10_second_device_exam_events_are_accepted",)

CLEAN_SUFFIXES = ("_KEY", "_TOKEN", "_SECRET", "_PASSWORD")
CLEAN_NAMES = ("AI_MEDIA_MODE", "AI_PROFILES_FILE", "LEARN_IELTS_AUTO")
SIX_DIGITS = re.compile(r"(?<!\d)\d{6}(?!\d)")
LABEL_AUDIO = re.compile(r"audio([1-4])\.[A-Za-z0-9]{2,4}")
LOOPBACK_HOSTS = ("127.0.0.1", "localhost", "::1")


@dataclass
class RunResult:
    returncode: int
    output: str = ""


def real_run(cmd: list[str], timeout: float, env: dict[str, str], cwd: Path, capture: bool) -> RunResult:
    if capture:
        done = subprocess.run(
            cmd, cwd=cwd, env=env, timeout=timeout, check=False,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace",
        )  # fmt: skip
        return RunResult(done.returncode, done.stdout or "")
    return RunResult(subprocess.run(cmd, cwd=cwd, env=env, timeout=timeout, check=False).returncode)


def real_probe(url: str) -> bool:
    try:
        parts = urllib.parse.urlsplit(url)
        connection = http.client.HTTPConnection(parts.hostname, parts.port, timeout=3)
        connection.request("GET", parts.path or "/")
        status = connection.getresponse().status
        connection.close()
        return status < 500
    except (OSError, ValueError, http.client.HTTPException):
        return False


@dataclass
class AcceptDeps:
    environ: dict[str, str] = field(default_factory=lambda: dict(os.environ))
    out: TextIO = field(default_factory=lambda: sys.stdout)
    err: TextIO = field(default_factory=lambda: sys.stderr)
    clock: Callable[[], float] = time.monotonic
    sleep: Callable[[float], None] = time.sleep
    run: Callable[[list[str], float, dict[str, str], Path, bool], RunResult] = real_run
    probe: Callable[[str], bool] = real_probe
    root: Path = Path(__file__).resolve().parents[1]
    samples: Path | None = None

    def samples_dir(self) -> Path:
        return self.samples or self.root / "samples"


def say(deps: AcceptDeps, text: str = "") -> None:
    print(text, file=deps.out)


def utc_now() -> str:
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


def slot_number(deps: AcceptDeps) -> int:
    text = deps.environ.get("LEARN_IELTS_SLOT", "0")
    if not re.fullmatch(r"[0-9]", text):
        raise Usage(f"LEARN_IELTS_SLOT must be a digit, got {text!r}.")
    return int(text)


def run_dir(deps: AcceptDeps) -> Path:
    override = deps.environ.get("LEARN_IELTS_ACCEPT_DIR")
    path = Path(override) if override else Path(f"/tmp/learn-ielts-accept-{slot_number(deps)}")
    path.mkdir(mode=0o700, parents=True, exist_ok=True)
    os.chmod(path, 0o700)
    return path


def write_private(path: Path, data: object) -> None:
    text = data if isinstance(data, str) else json.dumps(data, indent=2, sort_keys=True) + "\n"
    temporary = path.with_name(path.name + ".tmp")
    descriptor = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as handle:
        handle.write(text)
    os.chmod(temporary, 0o600)
    os.replace(temporary, path)


def read_json(path: Path) -> object | None:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None


def stack_urls(deps: AcceptDeps) -> tuple[str, str]:
    number = slot_number(deps)
    gateway = deps.environ.get("GATEWAY_URL") or f"http://{slot.LOOPBACK}:{8080 + 100 * number}"
    mailpit = deps.environ.get("MAILPIT_URL") or slot.service_env(number)["MAILPIT_URL"]
    return gateway.rstrip("/"), mailpit.rstrip("/")


def is_loopback(url: str) -> bool:
    try:
        return urllib.parse.urlsplit(url).hostname in LOOPBACK_HOSTS
    except ValueError:
        return False


# ---------------------------------------------------------------- pure measures


def normalise(text: str) -> str:
    return " ".join(str(text).split()).casefold()


def reduce_questions(section: object) -> list[dict]:
    """Keep only what the measures need: number, part, accepted answers, evidence times, flags."""
    questions = section.get("questions") if isinstance(section, dict) else None
    reduced = []
    for item in questions if isinstance(questions, list) else []:
        if not isinstance(item, dict) or not isinstance(item.get("number"), int):
            continue
        answers = item.get("answers") if isinstance(item.get("answers"), dict) else {}
        effective = answers.get("effective") if isinstance(answers.get("effective"), dict) else {}
        accepted = effective.get("accepted") if isinstance(effective.get("accepted"), list) else []
        evidence = item.get("evidence") if isinstance(item.get("evidence"), dict) else {}
        flags = item.get("flags") if isinstance(item.get("flags"), list) else []
        reduced.append(
            {
                "number": item["number"],
                "part": item.get("part") if isinstance(item.get("part"), int) else None,
                "accepted": [str(value) for value in accepted if isinstance(value, str)],
                "evidence_start_ms": evidence.get("start_ms") if isinstance(evidence.get("start_ms"), int) else None,
                "evidence_end_ms": evidence.get("end_ms") if isinstance(evidence.get("end_ms"), int) else None,
                "flags": [str(value) for value in flags if isinstance(value, str)],
            }
        )
    return reduced


def structure(questions: list[dict]) -> dict:
    """Criterion 1, machine part: 40 numbers once each, four parts of ten, no empty answer."""
    numbers = [q["number"] for q in questions]
    expected = range(1, len(PARTS) * QUESTIONS_PER_PART + 1)
    missing = [n for n in expected if n not in numbers]
    duplicates = sorted({n for n in numbers if numbers.count(n) > 1})
    per_part = {part: sum(1 for q in questions if q.get("part") == part) for part in PARTS}
    short_parts = {part: count for part, count in per_part.items() if count != QUESTIONS_PER_PART}
    empty = sorted(q["number"] for q in questions if not any(a.strip() for a in q.get("accepted", [])))
    needs_check = sum(1 for q in questions if any(f.startswith("NEEDS_CHECK") for f in q.get("flags", [])))
    problems = []
    if missing:
        problems.append(f"missing numbers: {missing}")
    if duplicates:
        problems.append(f"numbers seen twice: {duplicates}")
    for part, count in short_parts.items():
        problems.append(f"part {part} has {count} questions, not {QUESTIONS_PER_PART}")
    if empty:
        problems.append(f"no accepted answer: {empty}")
    if len(numbers) > len(expected) and not duplicates:
        problems.append(f"{len(numbers)} questions, not {len(expected)}")
    return {
        "count": len(numbers),
        "missing": missing,
        "duplicates": duplicates,
        "per_part": per_part,
        "short_parts": short_parts,
        "empty": empty,
        "needs_check": needs_check,
        "problems": problems,
        "ok": not problems and len(numbers) == len(expected),
    }


def accepted_set(question: dict) -> frozenset[str]:
    return frozenset(a.strip().casefold() for a in question.get("accepted", []) if a.strip())


def hand_fixes(baseline: list[dict], current: list[dict]) -> dict:
    before = {q["number"]: q for q in baseline}
    changed, moved, cleared = [], [], 0
    for question in current:
        old = before.get(question["number"])
        if old is None:
            continue
        if accepted_set(old) != accepted_set(question):
            changed.append(question["number"])
        old_start, new_start = old.get("evidence_start_ms"), question.get("evidence_start_ms")
        if old_start is not None and new_start is not None and abs(new_start - old_start) > EVIDENCE_MOVE_MS:
            moved.append(question["number"])
        if old.get("flags") and not question.get("flags"):
            cleared += 1
    return {
        "answers": len(changed),
        "answer_numbers": sorted(changed),
        "evidence_moved": sorted(moved),
        "flags_cleared": cleared,
    }


def truth_score(truth: dict, current: list[dict]) -> dict:
    by_number = {q["number"]: accepted_set(q) for q in current}
    right, wrong = 0, []
    for key, value in truth.items():
        wanted = [value] if isinstance(value, str) else [v for v in value if isinstance(v, str)]
        accepted = {normalise(a) for a in by_number.get(int(key), frozenset())}
        if any(normalise(w) in accepted for w in wanted):
            right += 1
        else:
            wrong.append(int(key))
    return {"n": len(truth), "right": right, "wrong": sorted(wrong)}


def load_truth(path: Path) -> dict | None:
    if not path.exists():
        return None
    data = read_json(path)
    if not isinstance(data, dict) or not data:
        raise Failure("truth.json must be an object: question number -> answer text.")
    for key, value in data.items():
        valid = isinstance(value, str) or (isinstance(value, list) and all(isinstance(v, str) for v in value))
        if not key.isdigit() or not valid:
            raise Failure(f"truth.json: bad entry {key!r}.")
    return data


def load_labels(path: Path) -> dict[int, dict]:
    """`{"<question>": {"audio": "audio1.mp3", "start_s": 12.4}}` -> number -> {part, start_ms}."""
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as problem:
        raise Failure(f"labels file cannot be read: {problem.strerror}") from None
    try:
        data = json.loads(text)
    except ValueError:
        raise Failure("labels file is not JSON.") from None
    if not isinstance(data, dict):
        raise Failure("labels file must be an object keyed by question number.")
    if len(data) > MAX_LABELS:
        raise Failure(f"labels file has {len(data)} entries; at most {MAX_LABELS}.")
    labels: dict[int, dict] = {}
    for key, entry in data.items():
        if not key.isdigit():
            raise Failure(f"labels file: key {key!r} is not a question number.")
        if not isinstance(entry, dict):
            raise Failure(f"labels file: entry {key} is not an object.")
        audio = entry.get("audio")
        match = LABEL_AUDIO.fullmatch(audio) if isinstance(audio, str) else None
        if match is None:
            raise Failure(f"labels file: entry {key} has an unknown audio name.")
        start = entry.get("start_s")
        if isinstance(start, bool) or not isinstance(start, (int, float)) or not math.isfinite(start) or start < 0:
            raise Failure(f"labels file: entry {key} has a bad start_s (need a number of seconds, 0 or more).")
        labels[int(key)] = {"part": int(match.group(1)), "start_ms": round(start * 1000)}
    return labels


def label_score(labels: dict[int, dict], evidence_ms: dict[int, int | None]) -> dict:
    n_per_part = {part: sum(1 for v in labels.values() if v["part"] == part) for part in PARTS}
    diffs, hits, not_found = [], 0, 0
    for number, label in labels.items():
        start = evidence_ms.get(number)
        if start is None:
            not_found += 1
            continue
        diff = abs(start - label["start_ms"])
        diffs.append(diff / 1000)
        if diff <= HIT_WINDOW_MS:
            hits += 1
    ordered = sorted(diffs)
    n = len(labels)
    return {
        "n": n,
        "n_per_part": n_per_part,
        "hits": hits,
        "share": hits / n if n else 0.0,
        "median": statistics.median(ordered) if ordered else None,
        "p90": ordered[math.ceil(0.9 * len(ordered)) - 1] if ordered else None,
        "worst": ordered[-1] if ordered else None,
        "not_found": not_found,
    }


def label_verdict(score: dict) -> tuple[str, str]:
    if score["n"] < MIN_LABELS or any(c < MIN_LABELS_PER_PART for c in score["n_per_part"].values()):
        return "WAITING", f"need at least {MIN_LABELS} marks and {MIN_LABELS_PER_PART} per part, have {score['n']}"
    return ("PASS" if score["share"] >= HIT_TARGET else "FAIL"), ""


def describe_score(score: dict) -> str:
    parts = "/".join(str(score["n_per_part"][p]) for p in PARTS)
    spread = ""
    if score["median"] is not None:
        spread = f", median {score['median']:.1f} s, p90 {score['p90']:.1f} s, worst {score['worst']:.1f} s"
    return (
        f"{score['hits']}/{score['n']} hand-marked questions within 2 s ({score['share'] * 100:.1f}%), "
        f"per part {parts}, {score['not_found']} without evidence{spread}"
    )


def evidence_by_number(questions: list[dict]) -> dict[int, int | None]:
    return {q["number"]: q.get("evidence_start_ms") for q in questions}


# ---------------------------------------------------------------- check


@dataclass
class Item:
    name: str
    ok: bool
    detail: str
    fix: str = ""
    blocks_import: bool = True
    why: str = ""


def file_sizes(directory: Path, pattern: str) -> list[Path]:
    try:
        return sorted(p for p in directory.glob(pattern) if p.is_file())
    except OSError:
        return []


def megabytes(path: Path) -> str:
    return f"{path.stat().st_size / 1024 / 1024:.1f} MB"


def find_audio(deps: AcceptDeps) -> dict[int, Path]:
    found: dict[int, Path] = {}
    for path in file_sizes(deps.samples_dir() / "audio", "*"):
        match = re.fullmatch(r"audio([1-4])(\.[A-Za-z0-9]+)?", path.name, re.IGNORECASE)
        if match:
            found[int(match.group(1))] = path
    return found


def preflight(deps: AcceptDeps) -> list[Item]:
    samples = deps.samples_dir()
    items: list[Item] = []
    pdfs = file_sizes(samples / "pdf", "*.pdf")
    items.append(
        Item(
            "book PDF in samples/pdf",
            len(pdfs) == 1,
            f"1 file, {megabytes(pdfs[0])}" if len(pdfs) == 1 else "",
            "put the book as the only .pdf in samples/pdf",
            why=f"found {len(pdfs)} PDF files, need exactly 1",
        )
    )
    audio = find_audio(deps)
    names_ok = sorted(audio) == [1, 2, 3, 4]
    detail = f"4 files, {', '.join(megabytes(audio[n]) for n in sorted(audio))}" if names_ok else ""
    why = f"found parts {sorted(audio)}, need audio1..audio4"
    items.append(Item("four audio files in samples/audio", names_ok, detail, "name them audio1.mp3 .. audio4.mp3", why=why))
    items.append(labels_item(samples / "labels.json"))
    truth = samples / "truth.json"
    items.append(
        Item(
            "samples/truth.json",
            truth.exists(),
            "present",
            blocks_import=False,
            why="absent: you will record criterion 2 by hand",
        )
    )
    gateway, mailpit = stack_urls(deps)
    items.append(
        Item("gateway answers", deps.probe(f"{gateway}/health"), "up", "python3 scripts/learn.py dev", True)
    )
    items.append(
        Item("Mailpit answers", deps.probe(f"{mailpit}/api/v1/info"), "up", "python3 scripts/learn.py dev", True)
    )
    items.extend(variable_items(deps))
    items.append(sandbox_item(deps))
    items.append(whisper_item(deps))
    return items


def labels_item(path: Path) -> Item:
    fix = "mark the questions with the label helper and save samples/labels.json"
    if not path.exists():
        return Item("samples/labels.json", False, "", fix, blocks_import=False, why="absent")
    try:
        labels = load_labels(path)
    except Failure as problem:
        return Item("samples/labels.json", False, "", fix, blocks_import=False, why=str(problem))
    per_part = {p: sum(1 for v in labels.values() if v["part"] == p) for p in PARTS}
    enough = len(labels) >= MIN_LABELS and all(c >= MIN_LABELS_PER_PART for c in per_part.values())
    text = f"{len(labels)} marks, per part {'/'.join(str(per_part[p]) for p in PARTS)}"
    why = f"{text}; need at least {MIN_LABELS} and {MIN_LABELS_PER_PART} per part"
    return Item("samples/labels.json", enough, text, fix, blocks_import=False, why=why)


def variable_items(deps: AcceptDeps) -> list[Item]:
    env = deps.environ
    items = []
    live = env.get("AI_MEDIA_MODE") == "live"
    items.append(Item("variable AI_MEDIA_MODE=live", live, "set", "export AI_MEDIA_MODE=live before 'learn.py dev'"))
    for name, fix in (
        ("ANTHROPIC_API_KEY", "start the stack with: scripts/with_env.sh python3 scripts/learn.py dev"),
        ("WHISPER_COMMAND", "install the Whisper command and export its name"),
        ("WHISPER_MODELS_DIR", "export the folder that holds the Whisper models"),
    ):
        items.append(Item(f"variable {name}", bool(env.get(name)), "set", fix))
    profile = env.get("AI_PROFILES_FILE")
    items.append(
        Item("variable AI_PROFILES_FILE", bool(profile), "set", "python3 scripts/learn.py accept profiles --model <id>")
    )
    if profile:
        try:
            clean = MODEL_PLACEHOLDER not in Path(profile).read_text(encoding="utf-8")
        except OSError:
            items.append(Item("AI profiles file readable", False, "", "run 'accept profiles --model <id>' again"))
        else:
            items.append(
                Item(f"AI profiles hold no {MODEL_PLACEHOLDER}", clean, "clean", "python3 scripts/learn.py accept profiles --model <id>")
            )
    return items


def sandbox_item(deps: AcceptDeps) -> Item:
    image = deps.environ.get("FILE_SANDBOX_IMAGE") or DEFAULT_SANDBOX_IMAGE
    fix = f"docker build -t {DEFAULT_SANDBOX_IMAGE} services/ai-media/sandbox"
    try:
        done = deps.run(["docker", "image", "inspect", image], 60, dict(deps.environ), deps.root, True)
        ok = done.returncode == 0
    except (FileNotFoundError, subprocess.TimeoutExpired):
        ok = False
    return Item("file sandbox image", ok, "present", fix)


def whisper_item(deps: AcceptDeps) -> Item:
    folder = deps.environ.get("WHISPER_MODELS_DIR")
    fix = f"download the {WHISPER_MODEL_NAME} model into WHISPER_MODELS_DIR"
    try:
        names = [p.name for p in Path(folder).iterdir()] if folder else []
    except OSError:
        names = []
    ok = any(WHISPER_MODEL_NAME in name for name in names)
    return Item(f"Whisper model {WHISPER_MODEL_NAME}", ok, "present", fix)


def cmd_check(deps: AcceptDeps) -> int:
    items = preflight(deps)
    for item in items:
        if item.ok:
            say(deps, f"ready    {item.name}: {item.detail}")
        else:
            reason = f" ({item.why})" if item.why else ""
            fix = f". Fix: {item.fix}" if item.fix else ""
            say(deps, f"MISSING  {item.name}{reason}{fix}")
    say(deps, "Note: this check cannot know whether you gave the cost permission (scripts/run.sh allow-cost).")
    missing = [i for i in items if not i.ok and i.blocks_import]
    if missing:
        say(deps, f"{len(missing)} item(s) missing.")
        return 1
    say(deps, "Everything for the live import is ready.")
    return 0


def blocking_missing(deps: AcceptDeps) -> list[Item]:
    return [i for i in preflight(deps) if not i.ok and i.blocks_import]


# ---------------------------------------------------------------- profiles


def cmd_profiles(args: list[str], deps: AcceptDeps) -> int:
    if len(args) != 2 or args[0] != "--model":
        raise Usage("Usage: accept profiles --model <id>")
    model = args[1]
    if not MODEL_ID.fullmatch(model):
        raise Usage("The model id may use letters, digits and . _ : - only (1 to 80 characters).")
    try:
        text = (deps.root.joinpath(*PROFILES_EXAMPLE)).read_text(encoding="utf-8")
    except OSError as problem:
        raise Failure(f"The example profiles cannot be read: {problem.strerror}") from None
    path = run_dir(deps) / "ai-profiles.json"
    write_private(path, text.replace(MODEL_PLACEHOLDER, model))
    say(deps, f"AI_PROFILES_FILE={path}")
    say(deps, "Export that variable before you start the stack with the real key.")
    return 0


# ---------------------------------------------------------------- http


@dataclass
class Reply:
    status: int
    headers: dict[str, str]
    body: bytes
    set_cookies: list[str] = field(default_factory=list)

    def json(self) -> object | None:
        try:
            return json.loads(self.body.decode("utf-8"))
        except ValueError:
            return None

    def code(self) -> str:
        data = self.json()
        return str(data.get("code", "")) if isinstance(data, dict) else ""


class Gateway:
    def __init__(self, base: str, deps: AcceptDeps):
        self.base = base
        self.deps = deps
        parts = urllib.parse.urlsplit(base)
        self.host, self.port = parts.hostname or "", parts.port or 80
        self.origin = f"{parts.scheme}://{parts.netloc}"
        self.cookies: dict[str, str] = {}
        self.persist: Callable[[], None] | None = None

    def cookie_header(self) -> str:
        return "; ".join(f"{name}={value}" for name, value in self.cookies.items())

    def send(self, method: str, url: str, body: bytes | None, headers: dict[str, str]) -> Reply:
        parts = urllib.parse.urlsplit(url)
        target = parts.path + (f"?{parts.query}" if parts.query else "")
        connection = http.client.HTTPConnection(parts.hostname, parts.port or 80, timeout=HTTP_TIMEOUT_SECONDS)
        try:
            connection.request(method, target, body=body, headers=headers)
            response = connection.getresponse()
            data = response.read()
            return Reply(
                response.status,
                {k.lower(): v for k, v in response.getheaders()},
                data,
                response.msg.get_all("Set-Cookie") or [],
            )
        finally:
            connection.close()

    def keep_cookies(self, reply: Reply) -> None:
        for line in reply.set_cookies:
            first = line.split(";", 1)[0]
            if "=" not in first:
                continue
            name, value = first.split("=", 1)
            if value == "" or "max-age=0" in line.lower():
                self.cookies.pop(name.strip(), None)
            else:
                self.cookies[name.strip()] = value.strip()

    def call(self, method: str, path: str, body: object | None = None, key: str | None = None) -> Reply:
        reply = self.request(method, path, body, key)
        if reply.status == 401 and REFRESH_COOKIE in self.cookies and not path.startswith(AUTH_PREFIX):
            if self.refresh():
                return self.request(method, path, body, key)
        return reply

    def refresh(self) -> bool:
        reply = self.request("POST", REFRESH_PATH)
        if reply.status != 200:
            return False
        if self.persist is not None:
            self.persist()
        return True

    def request(self, method: str, path: str, body: object | None = None, key: str | None = None) -> Reply:
        headers: dict[str, str] = {}
        if self.cookies:
            headers["Cookie"] = self.cookie_header()
        payload = None
        if body is not None:
            payload = json.dumps(body).encode("utf-8")
            headers["Content-Type"] = "application/json"
        write = method in ("POST", "PUT", "PATCH", "DELETE")
        if write:
            headers["X-Requested-With"] = "ielts-web"
            headers["Idempotency-Key"] = key or str(uuid.uuid4())
            if self.cookies:
                headers["Origin"] = self.origin
        for attempt in range(WRITE_ATTEMPTS):
            last = attempt + 1 == WRITE_ATTEMPTS
            try:
                reply = self.send(method, self.base + path, payload, headers)
            except (OSError, http.client.HTTPException):
                if last:
                    raise Failure(f"{method} {path}: the connection failed.") from None
                self.deps.sleep(1.0)
                continue
            if reply.status in TRANSIENT_STATUSES and not last:
                self.deps.sleep(1.0)
                continue
            self.keep_cookies(reply)
            return reply
        raise Failure(f"{method} {path}: no answer.")

    def get(self, path: str) -> Reply:
        return self.call("GET", path)


def need(reply: Reply, wanted: tuple[int, ...], what: str) -> Reply:
    if reply.status not in wanted:
        code = reply.code()
        raise Failure(f"{what} answered {reply.status}" + (f" {code}" if code else "") + ".")
    return reply


def sign_in(gateway: Gateway, mailpit: str, email: str, deps: AcceptDeps) -> None:
    known = mail_ids(mailpit, email, deps) or set()
    asked = gateway.call("POST", "/api/v1/auth/otp", {"email": email, "locale": "en"})
    if asked.status == 429 and asked.code() == "OTP_RATE_LIMITED":
        say(deps, f"The gateway asks to wait {OTP_WAIT_SECONDS} s before another code. Waiting...")
        deps.sleep(OTP_WAIT_SECONDS)
        asked = gateway.call("POST", "/api/v1/auth/otp", {"email": email, "locale": "en"})
    need(asked, (202,), "Asking for a sign-in code")
    data = asked.json()
    challenge = data.get("challenge_id") if isinstance(data, dict) else None
    if not isinstance(challenge, str):
        raise Failure("Asking for a sign-in code gave no challenge.")
    code = wait_for_code(mailpit, email, known, deps)
    device = {"name": "Acceptance kit", "platform": "web", "app_version": "0.0.0"}
    need(
        gateway.call("POST", "/api/v1/auth/otp/verify", {"challenge_id": challenge, "code": code, "device": device}),
        (200,),
        "Signing in",
    )


def mail_messages(mailpit: str, email: str, deps: AcceptDeps) -> list[dict] | None:
    url = f"{mailpit}/api/v1/search?query={urllib.parse.quote(f'to:{email}', safe='')}"
    try:
        data = Gateway(mailpit, deps).send("GET", url, None, {}).body
        messages = json.loads(data.decode("utf-8")).get("messages")
    except (OSError, ValueError, http.client.HTTPException, AttributeError):
        return None
    if not isinstance(messages, list):
        return None
    return [m for m in messages if isinstance(m, dict)]


def mail_ids(mailpit: str, email: str, deps: AcceptDeps) -> set[str] | None:
    messages = mail_messages(mailpit, email, deps)
    if messages is None:
        return None
    return {str(m["ID"]) for m in messages if m.get("ID") is not None}


def wait_for_code(mailpit: str, email: str, known: set[str], deps: AcceptDeps) -> str:
    deadline = deps.clock() + MAIL_DEADLINE_SECONDS
    while True:
        for message in mail_messages(mailpit, email, deps) or []:
            if message.get("ID") is not None and str(message["ID"]) in known:
                continue
            found = SIX_DIGITS.search(str(message.get("Snippet", "")))
            if found:
                return found.group(0)
        if deps.clock() >= deadline:
            raise Failure(f"No sign-in mail reached {email} within {MAIL_DEADLINE_SECONDS:.0f} s. Is Mailpit up?")
        deps.sleep(MAIL_POLL_SECONDS)


# ---------------------------------------------------------------- import


def upload_file(gateway: Gateway, path: Path, name: str, deps: AcceptDeps) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    size = path.stat().st_size
    created = need(
        gateway.call(
            "POST",
            "/api/v1/uploads",
            {"filename": name, "size_bytes": size, "sha256": digest.hexdigest(), "purpose": "import"},
        ),
        (200, 201),
        f"Starting the upload of {name}",
    ).json()
    if not isinstance(created, dict):
        raise Failure(f"Starting the upload of {name} gave no answer.")
    part_size, parts = created["part_size_bytes"], created["parts"]
    etags = []
    with open(path, "rb") as handle:
        for part in sorted(parts, key=lambda p: p["n"]):
            if not is_loopback(part["url"]):
                raise Failure("An upload address is not on this machine; nothing was sent there.")
            data = handle.read(part_size)
            put = None
            for attempt in range(WRITE_ATTEMPTS):
                try:
                    put = gateway.send("PUT", part["url"], data, {"Content-Length": str(len(data))})
                except (OSError, http.client.HTTPException):
                    put = None
                if put is not None and put.status < 500:
                    break
                deps.sleep(1.0)
            if put is None or put.status >= 300:
                raise Failure(f"Uploading part {part['n']} of {name} failed.")
            etags.append({"n": part["n"], "etag": put.headers.get("etag", "").strip('"')})
    done = need(
        gateway.call("POST", f"/api/v1/uploads/{created['upload_id']}/complete", {"etags": etags}),
        (200,),
        f"Finishing the upload of {name}",
    ).json()
    if not isinstance(done, dict) or not isinstance(done.get("file_id"), str):
        raise Failure(f"Finishing the upload of {name} gave no file id.")
    return done["file_id"]


class Timeline:
    def __init__(self, deps: AcceptDeps):
        self.deps = deps
        self.start = deps.clock()
        self.steps: list[dict] = []

    def mark(self, name: str) -> None:
        seconds = round(self.deps.clock() - self.start, 1)
        self.steps.append({"name": name, "seconds": seconds})
        say(self.deps, f"[{seconds:8.1f} s] {name}")


def failed_step(state: dict) -> tuple[str, str]:
    for step in state.get("steps", []):
        if isinstance(step, dict) and step.get("status") == "failed":
            return str(step.get("name", "?")), str(step.get("code", "?"))
    return str(state.get("state")), "?"


class ImportStopped(Exception):
    def __init__(self, message: str):
        super().__init__(message)
        self.message = message


def poll_state(
    gateway: Gateway, import_id: str, wanted: str, deadline_seconds: float, timeline: Timeline, deps: AcceptDeps
) -> dict:
    deadline = deps.clock() + deadline_seconds
    last = None
    while True:
        state = need(gateway.get(f"/api/v1/imports/{import_id}"), (200,), "Reading the import").json()
        if not isinstance(state, dict):
            raise Failure("Reading the import gave no state.")
        name = str(state.get("state"))
        if name != last:
            timeline.mark(f"state {name}")
            last = name
        if name == wanted:
            return state
        if name in ("failed", "rejected"):
            step, code = failed_step(state)
            raise ImportStopped(
                f"The import stopped at step '{step}' with code {code} (state {name}). "
                "The kit does not retry: a retry may call the AI again. Use retry in the web page if you want to."
            )
        if deps.clock() >= deadline:
            raise Failure(f"The import did not reach '{wanted}' within {deadline_seconds / 60:.0f} minutes.")
        deps.sleep(POLL_SECONDS)


def keep_session(gateway: Gateway, directory: Path, base: dict) -> None:
    def save() -> None:
        write_private(directory / "session.json", {**base, "cookies": gateway.cookies})

    gateway.persist = save
    save()


def refusal(message: str) -> Usage:
    return Usage(f"import refused: {message}")


def cmd_import(args: list[str], deps: AcceptDeps) -> int:
    live, again = "--live" in args, "--again" in args
    if any(a not in ("--live", "--again") for a in args):
        raise Usage("Usage: accept import --live [--again]")
    if not live:
        raise refusal("this step spends money. Add --live to run it for real.")
    gateway_url, mailpit = stack_urls(deps)
    if not is_loopback(gateway_url):
        raise refusal("the gateway address is not on this machine.")
    directory = run_dir(deps)
    if (directory / "import.json").exists() and not again:
        raise refusal("an import was already made in this run folder. Run again with --again to pay for another.")
    missing = blocking_missing(deps)
    if missing:
        raise refusal("run 'accept check'; missing: " + ", ".join(i.name for i in missing))
    pdfs = file_sizes(deps.samples_dir() / "pdf", "*.pdf")
    audio = find_audio(deps)
    if again:
        archive_previous(directory)

    gateway = Gateway(gateway_url, deps)
    timeline = Timeline(deps)
    email = f"accept-{uuid.uuid4().hex[:8]}@example.test"
    say(deps, "Signing in...")
    sign_in(gateway, mailpit, email, deps)
    keep_session(gateway, directory, {"email": email, "gateway": gateway_url})
    timeline.mark("signed in")

    uploads: dict[str, str] = {}
    sources = [(pdfs[0], pdfs[0].name)] + [(audio[n], f"t1_audio{n}.mp3") for n in (1, 2, 3, 4)]
    for path, name in sources:
        uploads[name] = upload_file(gateway, path, name, deps)
        timeline.mark(f"uploaded {name}")

    info: dict = {"email": email, "at": utc_now(), "files": uploads}
    try:
        created = need(
            gateway.call("POST", "/api/v1/imports", {"kind": "book", "file_ids": list(uploads.values())}),
            (200, 201, 202),
            "Creating the import",
        ).json()
        if not isinstance(created, dict) or not isinstance(created.get("id"), str):
            raise Failure("Creating the import gave no id.")
        import_id = created["id"]
        info["import_id"] = import_id
        write_private(directory / "import.json", {**info, "steps": timeline.steps})
        poll_state(gateway, import_id, "tests_detected", DETECT_DEADLINE_SECONDS, timeline, deps)
        detected = need(gateway.get(f"/api/v1/imports/{import_id}/detected-tests"), (200,), "Reading the tests found")
        items = (detected.json() or {}).get("items", []) if isinstance(detected.json(), dict) else []
        test_one = [t for t in items if isinstance(t, dict) and t.get("n") == 1 and "listening" in t.get("skills", [])]
        info["tests_found"] = [t.get("n") for t in items if isinstance(t, dict)]
        if not test_one:
            info["test_1_found"] = False
            write_private(directory / "import.json", {**info, "steps": timeline.steps})
            say(deps, f"Criterion 1 FAIL: Test 1 with Listening was not found. Tests found: {info['tests_found']}.")
            say(deps, "STOP. Ask the owner.")
            return 1
        info["test_1_found"] = True
        need(gateway.call("POST", f"/api/v1/imports/{import_id}/select-tests", {"tests": [1]}), (200, 202), "Choosing Test 1")
        timeline.mark("test 1 chosen")
        confirm_audio_map(gateway, import_id, uploads)
        poll_state(gateway, import_id, "preview", PREVIEW_DEADLINE_SECONDS, timeline, deps)
        section = need(
            gateway.get(f"/api/v1/imports/{import_id}/sections/listening"), (200,), "Reading the preview"
        ).json()
    except ImportStopped as stopped:
        write_private(directory / "import.json", {**info, "steps": timeline.steps, "stopped": stopped.message})
        say(deps, stopped.message)
        return 1
    except Failure as failure:
        if "import_id" not in info:
            raise
        message = f"{failure} {import_exists_text(info['import_id'])}"
        write_private(directory / "import.json", {**info, "steps": timeline.steps, "stopped": message})
        raise Failure(message) from None
    reduced = reduce_questions(section)
    baseline = directory / "baseline.json"
    if not baseline.exists():
        write_private(baseline, {"skill": "listening", "questions": reduced})
    info.update(
        steps=timeline.steps,
        questions=len(reduced),
        flags=sum(len(q["flags"]) for q in reduced),
    )
    write_private(directory / "import.json", info)
    next_steps(deps, gateway_url, mailpit, len(reduced))
    return 0


def import_exists_text(import_id: str) -> str:
    return (
        f"The import {import_id} exists and the AI may already have been paid: open it in the web and do not "
        "run import again. Use --again only to pay for a new one."
    )


def archive_previous(directory: Path) -> None:
    stamp = utc_now().replace(":", "").replace("-", "")
    target = directory / "previous" / stamp
    for name in ("import.json", "baseline.json", "current.json"):
        source = directory / name
        if source.exists():
            target.mkdir(mode=0o700, parents=True, exist_ok=True)
            source.rename(target / name)


def confirm_audio_map(gateway: Gateway, import_id: str, uploads: dict[str, str]) -> None:
    current = need(gateway.get(f"/api/v1/imports/{import_id}/audio-map"), (200,), "Reading the audio map").json()
    if isinstance(current, dict) and current.get("confirmed") is True:
        return
    rows = [{"file_id": uploads[f"t1_audio{n}.mp3"], "test": 1, "part": n} for n in (1, 2, 3, 4)]
    need(gateway.call("PUT", f"/api/v1/imports/{import_id}/audio-map", {"items": rows}), (200,), "Confirming the audio map")


def next_steps(deps: AcceptDeps, gateway_url: str, mailpit: str, questions: int) -> None:
    web = deps.environ.get("WEB_URL") or f"http://{slot.LOOPBACK}:{5173 + 100 * slot_number(deps)}"
    say(deps, "")
    say(deps, f"The draft is ready ({questions} questions). Now you:")
    say(deps, f"1. Open {web} and sign in with the address shown in the run folder (import.json).")
    say(deps, f"2. Ask for a code. If the page says to wait, wait 60 s. The code is in Mailpit: {mailpit}")
    say(deps, "3. Open the draft and compare every question with the book. Fix by hand what is wrong.")
    say(deps, "4. Do NOT press Finish yet.")
    say(deps, "5. Run: python3 scripts/learn.py accept measure")


# ---------------------------------------------------------------- measure


def stored_section(directory: Path, name: str) -> list[dict] | None:
    data = read_json(directory / name)
    return data.get("questions") if isinstance(data, dict) and isinstance(data.get("questions"), list) else None


def cmd_measure(deps: AcceptDeps) -> int:
    directory = run_dir(deps)
    info = read_json(directory / "import.json")
    baseline = stored_section(directory, "baseline.json")
    session = read_json(directory / "session.json")
    if not isinstance(info, dict) or baseline is None or not isinstance(session, dict) or "import_id" not in info:
        raise Failure("No import in this run folder. Run 'accept import --live' first.")
    gateway_url, mailpit = stack_urls(deps)
    if not is_loopback(gateway_url):
        raise Failure("The gateway address is not on this machine.")
    gateway = Gateway(gateway_url, deps)
    gateway.cookies = {str(k): str(v) for k, v in (session.get("cookies") or {}).items()}
    base = {k: v for k, v in session.items() if k != "cookies"}
    gateway.persist = lambda: write_private(directory / "session.json", {**base, "cookies": gateway.cookies})
    path = f"/api/v1/imports/{info['import_id']}/sections/listening"
    reply = gateway.get(path)
    if reply.status == 401:
        sign_in(gateway, mailpit, str(session.get("email", info.get("email", ""))), deps)
        keep_session(gateway, directory, base)
        reply = gateway.get(path)
    if reply.status in (404, 409):
        raise Failure("The preview is not served any more. Run measure before pressing Finish; the baseline is kept.")
    section = need(reply, (200,), "Reading the preview").json()
    current = reduce_questions(section)
    write_private(directory / "current.json", {"skill": "listening", "questions": current, "at": utc_now()})
    print_measures(deps, baseline, current, deps.samples_dir())
    return 0


def print_measures(deps: AcceptDeps, baseline: list[dict], current: list[dict], samples: Path) -> None:
    found = structure(current)
    say(deps, f"Criterion 1 (machine part): {structure_text(found)}")
    fixes = hand_fixes(baseline, current)
    say(deps, f"Hand fixes: {fixes_text(fixes)}")
    try:
        truth = load_truth(samples / "truth.json")
    except Failure as problem:
        truth = None
        say(deps, f"Criterion 2: {problem}")
    if truth is not None:
        score = truth_score(truth, current)
        say(deps, f"Criterion 2: {score['right']}/{score['n']} answers right; wrong: {score['wrong']}")
    else:
        say(deps, "Criterion 2: no truth.json; record it by hand: accept record 2 pass|fail")
    try:
        labels = load_labels(samples / "labels.json")
    except Failure as problem:
        say(deps, f"Criterion 3: {problem}")
        return
    say(deps, "Criterion 3, machine marks before your fixes: " + describe_score(label_score(labels, evidence_by_number(baseline))))
    say(deps, "Same score after your fixes (shown, not judged): " + describe_score(label_score(labels, evidence_by_number(current))))


def structure_text(found: dict) -> str:
    parts = "/".join(str(found["per_part"][p]) for p in PARTS)
    text = f"{found['count']} questions, per part {parts}, {found['needs_check']} flagged NEEDS_CHECK"
    return text + ("" if found["ok"] else "; " + "; ".join(found["problems"]))


def fixes_text(fixes: dict) -> str:
    return (
        f"{fixes['answers']} answers changed {fixes['answer_numbers']}, evidence moved over {EVIDENCE_MOVE_MS} ms "
        f"on {fixes['evidence_moved']}, {fixes['flags_cleared']} flags cleared"
    )


# ---------------------------------------------------------------- auto


def clean_environment(environ: dict[str, str]) -> dict[str, str]:
    def dropped(name: str) -> bool:
        return (
            name.endswith(CLEAN_SUFFIXES)
            or name in CLEAN_NAMES
            or name in AI_VARIABLES
            or name.startswith("WHISPER_")
        )

    return {k: v for k, v in environ.items() if not dropped(k)}


def parse_only(args: list[str]) -> set[int]:
    if not args:
        return {4, 5, 6, 7}
    if len(args) != 2 or args[0] != "--only":
        raise Usage("Usage: accept auto [--only 4,5,6,7]")
    try:
        chosen = {int(part) for part in args[1].split(",")}
    except ValueError:
        raise Usage("--only takes numbers from 4 to 7, like 4,6.") from None
    if not chosen or not chosen <= {4, 5, 6, 7}:
        raise Usage("--only takes numbers from 4 to 7, like 4,6.")
    return chosen


def outcome(result: str, value: str, reason: str = "") -> dict:
    return {"result": result, "value": value, "reason": reason}


def read_playwright(path: Path) -> list[dict]:
    data = read_json(path)
    found: list[dict] = []

    def walk(node: object) -> None:
        if not isinstance(node, dict):
            return
        for spec in node.get("specs", []) or []:
            for test in spec.get("tests", []) or []:
                status = {"expected": "passed", "unexpected": "failed", "flaky": "failed", "skipped": "skipped"}.get(
                    str(test.get("status")), "failed"
                )
                errors = " ".join(
                    str(error.get("message", ""))
                    for result in test.get("results", []) or []
                    for error in result.get("errors", []) or []
                )
                found.append(
                    {"title": spec.get("title", ""), "project": test.get("projectName", ""), "status": status, "errors": errors}
                )
        for child in node.get("suites", []) or []:
            walk(child)

    walk(data)
    return found


def count_text(tests: list[dict]) -> str:
    return f"{sum(1 for t in tests if t['status'] == 'passed')}/{len(tests)} passed"


def judge_network(tests: list[dict]) -> dict:
    by_title = {t["title"]: t for t in tests}
    wanted = list(NETWORK_CUT_TITLES) + [FULL_FLOW_TITLE]
    skipped = [t["title"] for t in tests if t["status"] == "skipped"]
    open_known = [t for t in skipped if t in KNOWN_OPEN_TITLES]
    note = f"known open bug, skipped: {len(open_known)}" if open_known else "skipped: 0"
    absent = [t for t in wanted if t not in by_title]
    if absent:
        return outcome("WAITING", note, f"test not found in the run: {absent[0]}")
    red = [t for t in wanted if by_title[t]["status"] != "passed"]
    value = f"{len(wanted) - len(red)}/{len(wanted)} passed; {note}; {E2E_NOTE}"
    if red:
        return outcome("FAIL", value + f"; first red: {red[0]}")
    return outcome("PASS", value)


def judge_privacy(tests: list[dict]) -> dict:
    api = [t for t in tests if t["project"] == "api"]
    flow = [t for t in tests if t["title"] == FULL_FLOW_TITLE]
    if not api:
        return outcome("WAITING", "", "no test of the api project in the run")
    red = [t["title"] for t in api + flow if t["status"] != "passed"]
    value = f"api {count_text(api)}; full flow {'passed' if flow and flow[0]['status'] == 'passed' else 'not passed'}; {E2E_NOTE}"
    if red or not flow:
        return outcome("FAIL" if red else "WAITING", value + (f"; first red: {red[0]}" if red else ""), "" if red else "full-flow test not found")
    return outcome("PASS", value)


ENVIRONMENT_HINTS = ("Executable doesn't exist", "chrome", "Docker", "docker")


def run_e2e(wanted: set[int], deps: AcceptDeps, directory: Path) -> dict[str, dict]:
    env = clean_environment(deps.environ)
    env["LEARN_IELTS_SLOT"] = str(slot_number(deps))
    result_file = directory / "e2e.json"
    env["PLAYWRIGHT_JSON_OUTPUT_NAME"] = str(result_file)
    results: dict[str, dict] = {}
    if 7 in wanted:
        try:
            dirty = deps.run(["git", "status", "--porcelain"], GIT_TIMEOUT_SECONDS, env, deps.root, True).output.strip()
        except (FileNotFoundError, subprocess.TimeoutExpired):
            dirty = ""
        if dirty:
            results["7"] = outcome("WAITING", "", "the working tree has uncommitted changes; commit or stash first")
            wanted = wanted - {7}
            if not wanted & {4, 6}:
                return results
    if result_file.exists():
        result_file.unlink()
    command = ["flock", DOCKER_TEST_LOCK, sys.executable, str(deps.root / "scripts" / "learn.py"), "e2e", "--reporter=list,json"]
    started = deps.clock()
    try:
        done = deps.run(command, E2E_TIMEOUT_SECONDS, env, deps.root, False)
    except FileNotFoundError as problem:
        reason = f"program not found: {problem.filename}"
        return {**results, **{str(n): outcome("WAITING", "", reason) for n in sorted(wanted & {4, 6, 7})}}
    except subprocess.TimeoutExpired:
        return {**results, **{str(n): outcome("FAIL", "", f"the e2e run took longer than {E2E_TIMEOUT_SECONDS} s") for n in sorted(wanted & {4, 6, 7})}}
    seconds = round(deps.clock() - started)
    tests = read_playwright(result_file)
    environment_problem = [t for t in tests if t["status"] == "failed" and any(h in t["errors"] for h in ENVIRONMENT_HINTS)]
    if not tests or environment_problem:
        reason = f"the e2e run could not complete (exit {done.returncode}); no usable result file" if not tests else (
            f"this machine cannot run the browser tests: {environment_problem[0]['title']}"
        )
        return {**results, **{str(n): outcome("WAITING", "", reason) for n in sorted(wanted & {4, 6, 7})}}
    if 4 in wanted:
        results["4"] = judge_network(tests)
    if 6 in wanted:
        results["6"] = judge_privacy(tests)
    if 7 in wanted:
        value = f"exit {done.returncode}, {seconds} s, clean tree, no key in the environment; {E2E_NOTE}"
        results["7"] = outcome("PASS" if done.returncode == 0 else "FAIL", value)
    return results


def run_scoring(deps: AcceptDeps) -> dict:
    env = clean_environment(deps.environ)
    try:
        done = deps.run(SCORING_COMMAND, CARGO_TIMEOUT_SECONDS, env, deps.root, True)
    except FileNotFoundError as problem:
        return outcome("WAITING", "", f"program not found: {problem.filename}")
    except subprocess.TimeoutExpired:
        return outcome("FAIL", "", "the scoring tests ran too long")
    totals = [(m.group(1), int(m.group(2)), int(m.group(3))) for m in re.finditer(r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed", done.output)]
    cases = read_json(deps.root.joinpath(*SCORING_CASES))
    count = len(cases) if isinstance(cases, list) else 0
    if not totals:
        return outcome("WAITING", "", f"no test result in the output (exit {done.returncode})")
    passed, failed = sum(t[1] for t in totals), sum(t[2] for t in totals)
    value = f"{passed} tests passed, {failed} failed, {count} cases (total only: the case file has no kinds); {E2E_NOTE}"
    if done.returncode != 0 or failed:
        return outcome("FAIL", value)
    if count < MIN_SCORING_CASES:
        return outcome("FAIL", value + f"; need at least {MIN_SCORING_CASES} cases")
    return outcome("PASS", value)


def cmd_auto(args: list[str], deps: AcceptDeps) -> int:
    wanted = parse_only(args)
    directory = run_dir(deps)
    results: dict[str, dict] = {}
    if 5 in wanted:
        results["5"] = run_scoring(deps)
    if wanted & {4, 6, 7}:
        results.update(run_e2e(wanted, deps, directory))
    stored = read_json(directory / "auto.json")
    merged = {**(stored if isinstance(stored, dict) else {}), **results, "at": utc_now()}
    write_private(directory / "auto.json", merged)
    for key in sorted(results):
        entry = results[key]
        label = entry["result"] + (f" ({entry['reason']})" if entry["reason"] else "")
        say(deps, f"Criterion {key}: {label}  {entry['value']}".rstrip())
    return 1 if any(r["result"] == "FAIL" for r in results.values()) else 0


# ---------------------------------------------------------------- record


def cmd_record(args: list[str], deps: AcceptDeps) -> int:
    value = None
    if "--value" in args:
        index = args.index("--value")
        if index + 1 >= len(args):
            raise Usage("--value needs a text.")
        value = args[index + 1]
        args = args[:index] + args[index + 2 :]
    if len(args) != 2 or args[0] not in [str(n) for n in CRITERIA] + ["cost"]:
        raise Usage("Usage: accept record <1..7|cost> <pass|fail|text> [--value TEXT]")
    directory = run_dir(deps)
    stored = read_json(directory / "records.json")
    records = stored if isinstance(stored, dict) else {}
    if args[0] == "cost":
        records["cost"] = {"value": args[1], "at": utc_now()}
    else:
        if args[1] not in ("pass", "fail"):
            raise Usage("The result must be pass or fail.")
        records[args[0]] = {"result": args[1].upper(), "value": value or "", "at": utc_now()}
    write_private(directory / "records.json", records)
    say(deps, f"Recorded {args[0]}.")
    return 0


# ---------------------------------------------------------------- report


@dataclass
class Row:
    number: int
    how: str
    value: str
    result: str

    @property
    def verdict(self) -> str:
        return self.result.split(" ", 1)[0]


def waiting(reason: str) -> str:
    return f"WAITING ({reason})"


def build_rows(directory: Path, samples: Path) -> list[Row]:
    info = read_json(directory / "import.json")
    baseline = stored_section(directory, "baseline.json")
    current = stored_section(directory, "current.json")
    stored_records = read_json(directory / "records.json")
    records = stored_records if isinstance(stored_records, dict) else {}
    stored_auto = read_json(directory / "auto.json")
    auto = stored_auto if isinstance(stored_auto, dict) else {}
    return [
        row_one(info, current, records),
        row_two(baseline, current, records, samples),
        row_three(baseline, samples),
    ] + [row_auto(n, auto, records) for n in (4, 5, 6, 7)]


def owner_record(records: dict, key: str) -> tuple[str | None, str]:
    entry = records.get(key)
    if isinstance(entry, dict) and entry.get("result") in ("PASS", "FAIL"):
        return entry["result"], str(entry.get("value", ""))
    return None, ""


def row_one(info: object, current: list[dict] | None, records: dict) -> Row:
    how = "machine structure plus your comparison with the book"
    if isinstance(info, dict) and info.get("test_1_found") is False:
        return Row(1, how, f"Test 1 Listening not found; tests found {info.get('tests_found')}", "FAIL")
    if current is None:
        return Row(1, how, "-", waiting("run accept import, then accept measure"))
    found = structure(current)
    verdict, note = owner_record(records, "1")
    value = structure_text(found) + (f"; you said: {note}" if note else "")
    if not found["ok"] or verdict == "FAIL":
        return Row(1, how, value, "FAIL")
    if verdict == "PASS":
        return Row(1, how, value, "PASS")
    return Row(1, how, value, waiting("you must compare with the book: accept record 1 pass|fail"))


def row_two(baseline: list[dict] | None, current: list[dict] | None, records: dict, samples: Path) -> Row:
    how = "answers after your fixes, against truth.json or your record"
    fixes = hand_fixes(baseline, current) if baseline is not None and current is not None else None
    fix_text = f"{fixes['answers']} hand fixes" if fixes else "hand fixes unknown"
    try:
        truth = load_truth(samples / "truth.json")
    except Failure as problem:
        return Row(2, how, fix_text, waiting(str(problem)))
    verdict, note = owner_record(records, "2")
    if truth is not None:
        if current is None:
            return Row(2, how, fix_text, waiting("run accept measure"))
        score = truth_score(truth, current)
        value = f"{score['right']}/{score['n']} right, wrong {score['wrong']}; {fix_text}"
        if score["n"] < len(PARTS) * QUESTIONS_PER_PART:
            return Row(2, how, value, waiting(f"truth.json has {score['n']} answers, need 40"))
        return Row(2, how, value, "PASS" if not score["wrong"] else "FAIL")
    value = fix_text + (f"; you said: {note}" if note else "")
    if verdict is None:
        return Row(2, how, value, waiting("no truth.json: record it by hand: accept record 2 pass|fail"))
    return Row(2, how, value, verdict)


def row_three(baseline: list[dict] | None, samples: Path) -> Row:
    how = "machine marks before any hand fix, against your hand marks"
    if baseline is None:
        return Row(3, how, "-", waiting("run accept import first"))
    try:
        labels = load_labels(samples / "labels.json")
    except Failure as problem:
        return Row(3, how, "-", waiting(str(problem)))
    score = label_score(labels, evidence_by_number(baseline))
    verdict, reason = label_verdict(score)
    value = describe_score(score) + " (the hand-marked questions, not all 40)"
    return Row(3, how, value, verdict if verdict != "WAITING" else waiting(reason))


def row_auto(number: int, auto: dict, records: dict) -> Row:
    how = "existing tests on the AI-written test" if number != 5 else "scoring tests and case file"
    entry = auto.get(str(number))
    if not isinstance(entry, dict):
        return Row(number, how, "-", waiting(f"run accept auto --only {number}"))
    verdict, note = owner_record(records, str(number))
    value = str(entry.get("value", "")) + (f"; you said: {verdict} {note}".rstrip() if verdict else "")
    result = str(entry.get("result"))
    if result == "WAITING":
        return Row(number, how, value, waiting(str(entry.get("reason", ""))))
    if verdict == "FAIL":
        result = "FAIL"
    return Row(number, how, value, result)


def render_report(rows: list[Row], directory: Path) -> str:
    lines = ["| # | Criterion | Measured how | Number | Result |", "|---|---|---|---|---|"]
    for row in rows:
        lines.append(f"| {row.number} | {CRITERIA[row.number]} | {row.how} | {row.value} | {row.result} |")
    info = read_json(directory / "import.json")
    lines += ["", "Seconds per import step:"]
    steps = info.get("steps", []) if isinstance(info, dict) else []
    lines += [f"- {s['name']}: {s['seconds']} s" for s in steps] or ["- not measured (no import in this run folder)"]
    baseline, current = stored_section(directory, "baseline.json"), stored_section(directory, "current.json")
    if baseline is not None and current is not None:
        lines.append(f"Hand fixes: {hand_fixes(baseline, current)['answers']}")
    else:
        lines.append("Hand fixes: not measured")
    stored_records = read_json(directory / "records.json")
    cost = stored_records.get("cost") if isinstance(stored_records, dict) else None
    if isinstance(cost, dict):
        lines.append(f"Cost (your note; the kit cannot read the provider's bill): {cost.get('value')}")
    else:
        lines.append("Cost: not recorded. Read it on the provider's page, then: accept record cost \"<amount>\"")
    for row in rows:
        if row.verdict == "FAIL":
            lines.append(f"STOP. Criterion {row.number} is not met. Do not open slice 2. Ask the owner.")
    return "\n".join(lines) + "\n"


def cmd_report(deps: AcceptDeps) -> int:
    directory = run_dir(deps)
    rows = build_rows(directory, deps.samples_dir())
    text = render_report(rows, directory)
    write_private(directory / "report.md", text)
    say(deps, text.rstrip())
    verdicts = [row.verdict for row in rows]
    if "FAIL" in verdicts:
        return 1
    return 2 if "WAITING" in verdicts else 0


# ---------------------------------------------------------------- entry


def main(argv: list[str], deps: AcceptDeps) -> int:
    if len(argv) < 2 or argv[0] != "accept" or argv[1] not in STEPS:
        raise Usage(USAGE)
    step, rest = argv[1], argv[2:]
    if step in ("check", "measure", "report"):
        if rest:
            raise Usage(f"'accept {step}' takes no arguments.")
        return {"check": cmd_check, "measure": cmd_measure, "report": cmd_report}[step](deps)
    handlers = {
        "profiles": cmd_profiles,
        "import": cmd_import,
        "auto": cmd_auto,
        "record": cmd_record,
    }
    return handlers[step](rest, deps)
