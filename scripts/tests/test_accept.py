import io
import json
import os
import socket
import stat
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

SCRIPTS = Path(__file__).resolve().parents[1]
ROOT = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
import learn  # noqa: E402
import learn_accept as accept  # noqa: E402

COOKIE_VALUE = "COOKIE-VALUE-7731"
PROMPT_TEXT = "SECRET PROMPT TEXT from the book"
EVIDENCE_TEXT = "SECRET EVIDENCE SENTENCE"
PAGE_URL = "https://pages.example.test/page-17.png?token=abc"
PRIVATE_STRINGS = (PROMPT_TEXT, EVIDENCE_TEXT, PAGE_URL)


def question(number, accepted=None, start_ms=None, flags=None, part=None):
    return {
        "number": number,
        "part": part or (number - 1) // 10 + 1,
        "accepted": ["answer"] if accepted is None else accepted,
        "evidence_start_ms": start_ms,
        "evidence_end_ms": None if start_ms is None else start_ms + 1000,
        "flags": flags or [],
    }


def forty():
    return [question(n, start_ms=n * 1000) for n in range(1, 41)]


def preview_section(questions=None):
    """The shape of getImportSection, with text the kit must never keep."""
    items = []
    for item in questions or forty():
        row = {
            "number": item["number"],
            "part": item["part"],
            "question_type": "note_completion",
            "prompt": PROMPT_TEXT,
            "answers": {"effective": {"source": "original", "accepted": item["accepted"], "group": None}, "ai": None, "user": None},
            "page_ref": {"page": 3, "bbox": [0, 0, 1, 1], "url": PAGE_URL},
            "flags": item["flags"],
        }
        if item["evidence_start_ms"] is not None:
            row["evidence"] = {
                "text": EVIDENCE_TEXT,
                "start_ms": item["evidence_start_ms"],
                "end_ms": item["evidence_end_ms"],
                "align_score": 0.9,
            }
        items.append(row)
    return {"skill": "listening", "revision": 1, "parts": [], "questions": items, "warnings": []}


class FakeStack:
    """A gateway, a file store and a mailbox in one local server that records every request."""

    def __init__(self):
        self.requests = []
        self.states = ["uploaded", "paged", "tests_detected", "tests_selected", "recognized", "aligned", "preview"]
        self.state_calls = 0
        self.otp_answers = [202]
        self.detected = [{"n": 1, "printed_page": 8, "skills": ["listening", "reading"], "audio_matched": True}]
        self.section_status = [200]
        self.section = preview_section()
        self.failed_steps = None
        self.audio_map_confirmed = False
        self.uploads = 0
        self.rotating = False
        self.expire_every = None
        self.api_calls = 0
        self.current_at = None
        self.current_rt = None
        self.issued = 0
        self.refresh_values = []
        self.reused = 0
        self.drop_state = 0
        self.mail_batches = None
        stack = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                stack.handle(self, "GET")

            def do_POST(self):
                stack.handle(self, "POST")

            def do_PUT(self):
                stack.handle(self, "PUT")

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.base = f"http://127.0.0.1:{self.server.server_address[1]}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()

    def paths(self, method=None):
        return [r["path"] for r in self.requests if method is None or r["method"] == method]

    def find(self, method, fragment):
        return [r for r in self.requests if r["method"] == method and fragment in r["path"]]

    def reply(self, handler, status, body=None, headers=None):
        data = json.dumps(body).encode() if body is not None else b""
        handler.send_response(status)
        handler.send_header("Content-Type", "application/json")
        handler.send_header("Content-Length", str(len(data)))
        for name, value in (headers or {}).items():
            handler.send_header(name, value)
        handler.end_headers()
        handler.wfile.write(data)

    def handle(self, handler, method):
        length = int(handler.headers.get("Content-Length") or 0)
        raw = handler.rfile.read(length) if length else b""
        path = handler.path
        try:
            body = json.loads(raw) if raw and path.startswith("/api") else None
        except ValueError:
            body = None
        self.requests.append({"method": method, "path": path, "headers": dict(handler.headers), "body": body, "size": len(raw)})
        route = urlsplit(path).path
        if route == "/mailpit/api/v1/search":
            if self.mail_batches is not None:
                batch = self.mail_batches.pop(0) if len(self.mail_batches) > 1 else self.mail_batches[0]
                return self.reply(handler, 200, {"messages": batch})
            return self.reply(handler, 200, {"messages": [{"Snippet": "Your code is 482913."}]})
        if self.rotating and route == "/api/v1/auth/refresh":
            return self.refresh(handler)
        if self.rotating and route.startswith("/api/v1/") and not route.startswith("/api/v1/auth/"):
            self.api_calls += 1
            if self.expire_every and self.api_calls % self.expire_every == 0:
                self.current_at = None
            cookie = handler.headers.get("Cookie") or ""
            if self.current_at is None or f"ielts_at={self.current_at}" not in cookie:
                return self.reply(handler, 401, {"code": "UNAUTHORIZED", "status": 401})
        if route == "/api/v1/auth/otp":
            status = self.otp_answers.pop(0) if len(self.otp_answers) > 1 else self.otp_answers[0]
            if status == 429:
                return self.reply(handler, 429, {"code": "OTP_RATE_LIMITED", "status": 429})
            return self.reply(handler, 202, {"challenge_id": "challenge-1"})
        if route == "/api/v1/auth/otp/verify":
            if self.rotating:
                return self.issue(handler)
            return self.reply(handler, 200, {"session_id": "s"}, {"Set-Cookie": f"session={COOKIE_VALUE}; Path=/; HttpOnly"})
        if route == "/api/v1/uploads":
            self.uploads += 1
            upload_id = f"up-{self.uploads}"
            parts = [{"n": 1, "url": f"{self.base}/s3/{upload_id}/1"}]
            return self.reply(handler, 201, {"upload_id": upload_id, "part_size_bytes": 1 << 20, "parts": parts, "expires_at": "x"})
        if route.startswith("/s3/"):
            return self.reply(handler, 200, None, {"ETag": '"etag-1"'})
        if route.startswith("/api/v1/uploads/") and route.endswith("/complete"):
            return self.reply(handler, 200, {"file_id": "file-" + route.split("/")[4], "kind": "pdf"})
        if route == "/api/v1/imports" and method == "POST":
            return self.reply(handler, 202, {"id": "import-1", "state": "uploaded"})
        if route == "/api/v1/imports/import-1" and method == "GET":
            return self.import_state(handler)
        if route.endswith("/detected-tests"):
            return self.reply(handler, 200, {"items": self.detected})
        if route.endswith("/select-tests"):
            return self.reply(handler, 202, {"id": "import-1", "state": "tests_selected"})
        if route.endswith("/audio-map") and method == "GET":
            return self.reply(handler, 200, {"confirmed": self.audio_map_confirmed, "items": []})
        if route.endswith("/audio-map") and method == "PUT":
            return self.reply(handler, 200, {"items": []})
        if route.endswith("/sections/listening"):
            status = self.section_status.pop(0) if len(self.section_status) > 1 else self.section_status[0]
            if status != 200:
                return self.reply(handler, status, {"code": "NOT_READY", "status": status})
            return self.reply(handler, 200, self.section)
        return self.reply(handler, 404, {"code": "NOT_FOUND"})

    def issue(self, handler):
        self.issued += 1
        self.current_at, self.current_rt = f"at-{self.issued}", f"rt-{self.issued}"
        handler.send_response(200)
        handler.send_header("Content-Type", "application/json")
        handler.send_header("Content-Length", "2")
        handler.send_header("Set-Cookie", f"ielts_at={self.current_at}; Path=/; HttpOnly")
        handler.send_header("Set-Cookie", f"ielts_rt={self.current_rt}; Path=/api/v1/auth; HttpOnly")
        handler.end_headers()
        handler.wfile.write(b"{}")

    def refresh(self, handler):
        sent = handler.headers.get("Cookie") or ""
        self.refresh_values.append(sent)
        if f"ielts_rt={self.current_rt}" not in sent:
            self.reused += 1
            return self.reply(handler, 401, {"code": "REFRESH_REUSED", "status": 401})
        return self.issue(handler)

    def import_state(self, handler):
        if self.drop_state:
            self.drop_state -= 1
            handler.close_connection = True
            handler.connection.shutdown(socket.SHUT_RDWR)
            return
        index = min(self.state_calls, len(self.states) - 1)
        self.state_calls += 1
        state = self.states[index]
        steps = []
        if state == "failed":
            steps = [{"name": self.failed_steps or "recognized", "status": "failed", "code": "AI_PROVIDER_DOWN"}]
        self.reply(handler, 200, {"id": "import-1", "kind": "book", "state": state, "selected_tests": [1], "steps": steps, "sections": {}})


class Clock:
    def __init__(self):
        self.now = 1000.0
        self.slept = []

    def time(self):
        return self.now

    def sleep(self, seconds):
        self.slept.append(seconds)
        self.now += seconds


class FakeRun:
    def __init__(self):
        self.calls = []
        self.git_output = ""
        self.cargo_output = "test result: ok. 6 passed; 0 failed; 0 ignored"
        self.cargo_code = 0
        self.e2e_json = None
        self.e2e_code = 0
        self.docker_ok = True
        self.missing = set()
        self.env_of = {}

    def __call__(self, cmd, timeout, env, cwd, capture):
        self.calls.append(list(cmd))
        program = "flock" if cmd[0] == "flock" else cmd[0]
        if program in self.missing:
            raise FileNotFoundError(2, "not found", program)
        self.env_of[program] = dict(env)
        if cmd[0] == "docker":
            return accept.RunResult(0 if self.docker_ok else 1)
        if cmd[0] == "git":
            return accept.RunResult(0, self.git_output)
        if cmd[0] == "cargo":
            return accept.RunResult(self.cargo_code, self.cargo_output)
        if cmd[0] == "flock":
            if self.e2e_json is not None:
                Path(env["PLAYWRIGHT_JSON_OUTPUT_NAME"]).write_text(json.dumps(self.e2e_json))
            return accept.RunResult(self.e2e_code)
        return accept.RunResult(0)


def spec(title, project, status="expected", message=""):
    results = [{"errors": [{"message": message}]}] if message else []
    return {"title": title, "tests": [{"projectName": project, "status": status, "results": results}]}


def passing_e2e(extra=None):
    specs = [spec(t, "browser") for t in accept.NETWORK_CUT_TITLES]
    specs.append(spec(accept.FULL_FLOW_TITLE, "browser"))
    specs.append(spec(accept.KNOWN_OPEN_TITLES[0], "browser", "skipped"))
    specs += [spec(f"f10_api_case_{i}", "api") for i in range(5)]
    specs += extra or []
    return {"suites": [{"title": "file", "specs": specs[:3], "suites": [{"title": "inner", "specs": specs[3:]}]}]}


class AcceptCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name) / "run"
        self.samples = Path(self.tmp.name) / "samples"
        self.clock = Clock()
        self.run_fake = FakeRun()
        self.out, self.err = io.StringIO(), io.StringIO()
        self.stack = None

    def start_stack(self):
        self.stack = FakeStack()
        self.addCleanup(self.stack.close)
        return self.stack

    def make_samples(self, labels=True):
        (self.samples / "pdf").mkdir(parents=True)
        (self.samples / "audio").mkdir()
        (self.samples / "pdf" / "book.pdf").write_bytes(b"%PDF-1.4 test")
        for n in range(1, 5):
            (self.samples / "audio" / f"audio{n}.mp3").write_bytes(b"ID3" + bytes([n]) * 10)
        if labels:
            write_labels(self.samples / "labels.json", 24)

    def environ(self, **extra):
        whisper = Path(self.tmp.name) / "whisper"
        (whisper / "medium.en").mkdir(parents=True, exist_ok=True)
        profiles = Path(self.tmp.name) / "profiles.json"
        profiles.write_text('{"profiles": []}')
        env = {
            "LEARN_IELTS_SLOT": "2",
            "LEARN_IELTS_ACCEPT_DIR": str(self.dir),
            "AI_MEDIA_MODE": "live",
            "ANTHROPIC_API_KEY": "sk-test-SECRETSECRET",
            "WHISPER_COMMAND": "whisper-cli",
            "WHISPER_MODELS_DIR": str(whisper),
            "AI_PROFILES_FILE": str(profiles),
        }
        if self.stack:
            env["GATEWAY_URL"] = self.stack.base
            env["MAILPIT_URL"] = self.stack.base + "/mailpit"
        env.update(extra)
        return env

    def deps(self, environ=None, root=None):
        return accept.AcceptDeps(
            environ=environ if environ is not None else self.environ(),
            out=self.out,
            err=self.err,
            clock=self.clock.time,
            sleep=self.clock.sleep,
            run=self.run_fake,
            probe=lambda url: True,
            root=root or ROOT,
            samples=self.samples,
        )

    def go(self, *argv, environ=None, root=None):
        try:
            code = accept.main(["accept", *argv], self.deps(environ, root))
        except accept.Usage as problem:
            print(str(problem), file=self.err)
            code = 2
        except accept.Failure as problem:
            print(str(problem), file=self.err)
            code = 1
        return code

    def output(self):
        return self.out.getvalue()

    def read(self, name):
        return json.loads((self.dir / name).read_text())


def write_labels(path, count, per_part=None, start_s=1.0):
    data = {}
    for index in range(count):
        part = (index % 4) + 1
        data[str(index + 1)] = {"audio": f"audio{part}.mp3", "start_s": start_s * (index + 1)}
    Path(path).write_text(json.dumps(data))


class PureMeasureTest(unittest.TestCase):
    def test_f01_r13_structure_accepts_40_in_four_parts(self):
        found = accept.structure(forty())
        self.assertTrue(found["ok"])
        self.assertEqual(found["problems"], [])
        self.assertEqual(found["per_part"], {1: 10, 2: 10, 3: 10, 4: 10})

    def test_f01_r13_structure_names_missing_duplicate_and_short_part(self):
        questions = [q for q in forty() if q["number"] != 17]
        questions.append(question(22))
        found = accept.structure(questions)
        self.assertFalse(found["ok"])
        self.assertEqual(found["missing"], [17])
        self.assertEqual(found["duplicates"], [22])
        self.assertEqual(found["short_parts"], {2: 9, 3: 11})
        text = " ".join(found["problems"])
        self.assertIn("17", text)
        self.assertIn("22", text)
        self.assertIn("part 2 has 9", text)

    def test_f01_r13_structure_counts_empty_answers_and_flags(self):
        questions = forty()
        questions[4]["accepted"] = ["  "]
        questions[5]["flags"] = ["NEEDS_CHECK_OCR"]
        found = accept.structure(questions)
        self.assertFalse(found["ok"])
        self.assertEqual(found["empty"], [5])
        self.assertEqual(found["needs_check"], 1)

    def labels(self, count, offset_ms, misses=0, none=0, per_part=None):
        labels, evidence = {}, {}
        for index in range(count):
            number = index + 1
            part = (index % 4) + 1 if per_part is None else per_part[index]
            labels[number] = {"part": part, "start_ms": number * 10_000}
            evidence[number] = number * 10_000 + 500
        for number in range(1, misses + 1):
            evidence[number] = labels[number]["start_ms"] + offset_ms
        for number in range(count - none + 1, count + 1):
            evidence[number] = None
        return labels, evidence

    def test_f01_r17_label_score_counts_hits_within_two_seconds(self):
        labels, evidence = self.labels(24, 2010, misses=1, none=1)
        evidence[24] = None
        score = accept.label_score(labels, evidence)
        self.assertEqual(score["n"], 24)
        self.assertEqual(score["hits"], 22)
        self.assertAlmostEqual(score["share"], 22 / 24, places=4)
        self.assertEqual(score["not_found"], 1)
        # 22 diffs of 0.5 s (1 of 2.01 s is a miss, 1 has no evidence); the 23 diffs are sorted
        self.assertEqual(score["median"], 0.5)
        self.assertEqual(score["p90"], 0.5)
        self.assertEqual(score["worst"], 2.01)
        self.assertEqual(score["n_per_part"], {1: 6, 2: 6, 3: 6, 4: 6})

    def test_f01_r17_p90_uses_the_nearest_rank(self):
        labels, evidence = {}, {}
        for number in range(1, 11):
            labels[number] = {"part": 1, "start_ms": 0}
            evidence[number] = number * 100
        score = accept.label_score(labels, evidence)
        self.assertEqual(score["median"], 0.55)
        self.assertEqual(score["p90"], 0.9)

    def test_f01_r17_two_second_edge_is_a_hit(self):
        score = accept.label_score({1: {"part": 1, "start_ms": 12_000}}, {1: 14_000})
        self.assertEqual(score["hits"], 1)
        score = accept.label_score({1: {"part": 1, "start_ms": 12_000}}, {1: 10_000})
        self.assertEqual(score["hits"], 1)

    def test_f01_r17_too_few_marks_is_waiting(self):
        labels, evidence = self.labels(19, 0)
        verdict, reason = accept.label_verdict(accept.label_score(labels, evidence))
        self.assertEqual(verdict, "WAITING")
        self.assertIn("19", reason)
        parts = [1] * 4 + [2] * 5 + [3] * 6 + [4] * 6
        labels, evidence = self.labels(21, 0, per_part=parts)
        verdict, reason = accept.label_verdict(accept.label_score(labels, evidence))
        self.assertEqual(verdict, "WAITING")
        self.assertNotEqual(verdict, "PASS")

    def test_f01_r17_share_at_ninety_percent_passes(self):
        labels, evidence = self.labels(20, 5000, misses=2)
        self.assertEqual(accept.label_verdict(accept.label_score(labels, evidence))[0], "PASS")

    def test_f02_r06_hand_fixes_counted_from_baseline(self):
        base = [question(n, start_ms=10_000, flags=["NEEDS_CHECK_X"] if n == 5 else []) for n in range(1, 6)]
        now = [dict(q, accepted=list(q["accepted"]), flags=list(q["flags"])) for q in base]
        now[0]["accepted"] = ["other"]
        now[1]["accepted"] = ["ANSWER "]
        now[2]["accepted"] = ["answer", "second"]
        now[3]["evidence_start_ms"] = 10_700
        now[4]["flags"] = []
        found = accept.hand_fixes(base, now)
        self.assertEqual(found["answers"], 2)
        self.assertEqual(found["answer_numbers"], [1, 3])
        self.assertEqual(found["evidence_moved"], [4])
        self.assertEqual(found["flags_cleared"], 1)
        self.assertNotIn("other", json.dumps(found))

    def test_f02_r06_truth_score_ignores_case_and_spaces(self):
        current = [question(1, ["library "]), question(2, ["a   b"]), question(3, ["x"])]
        score = accept.truth_score({"1": "Library", "2": "A B", "3": "y"}, current)
        self.assertEqual(score["right"], 2)
        self.assertEqual(score["wrong"], [3])

    def test_f01_r13_reduce_keeps_no_book_text(self):
        reduced = accept.reduce_questions(preview_section())
        self.assertEqual(len(reduced), 40)
        text = json.dumps(reduced)
        for private in PRIVATE_STRINGS:
            self.assertNotIn(private, text)


class LabelsFileTest(AcceptCase):
    def refused(self, content):
        path = Path(self.tmp.name) / "labels.json"
        path.write_text(content)
        with self.assertRaises(accept.Failure) as caught:
            accept.load_labels(path)
        return str(caught.exception)

    def test_f01_r17_bad_labels_file_is_refused(self):
        self.assertIn("7", self.refused('{"7": {"audio": "audio1.mp3", "start_s": -1}}'))
        self.assertIn("7", self.refused('{"7": {"audio": "audio1.mp3", "start_s": NaN}}'))
        self.assertIn("7", self.refused('{"7": {"audio": "audio1.mp3", "start_s": "12"}}'))
        self.assertIn("7", self.refused('{"7": {"audio": "audio9.mp3", "start_s": 1}}'))
        many = {str(n): {"audio": "audio1.mp3", "start_s": 1} for n in range(1, 202)}
        self.assertIn("201", self.refused(json.dumps(many)))
        self.assertIn("not JSON", self.refused("nope"))

    def test_f01_r17_bad_labels_in_measure_exit_one_without_traceback(self):
        self.make_samples(labels=False)
        (self.samples / "labels.json").write_text('{"7": {"audio": "audio9.mp3", "start_s": 1}}')
        code = self.go("report")
        self.assertEqual(code, 2)
        self.assertNotIn("Traceback", self.output() + self.err.getvalue())


class CheckTest(AcceptCase):
    def test_f01_r13_check_lists_every_missing_item_and_prints_no_secret(self):
        environ = {"LEARN_IELTS_SLOT": "2", "LEARN_IELTS_ACCEPT_DIR": str(self.dir), "ANTHROPIC_API_KEY": "sk-test-SECRETSECRET"}
        self.run_fake.docker_ok = False
        code = self.go("check", environ=environ)
        text = self.output()
        self.assertEqual(code, 1)
        for name in ("AI_MEDIA_MODE", "WHISPER_COMMAND", "WHISPER_MODELS_DIR", "AI_PROFILES_FILE", "file sandbox image", "book PDF", "audio files"):
            line = next((line for line in text.splitlines() if name in line), "")
            self.assertTrue(line.startswith("MISSING"), f"{name}: {line!r}")
            self.assertIn("Fix:", line)
        self.assertIn("docker build -t learn-ielts/file-sandbox:1", text)
        for secret in ("sk-test", "SECRETSECRET", "CRET"):
            self.assertNotIn(secret, text + self.err.getvalue())
        self.assertIn("cost permission", text)

    def test_f01_r13_check_ready_when_everything_is_there(self):
        self.make_samples()
        code = self.go("check")
        self.assertEqual(code, 0, self.output())
        self.assertNotIn("MISSING  variable", self.output())
        self.assertIn(["docker", "image", "inspect", "learn-ielts/file-sandbox:1"], self.run_fake.calls)

    def test_f01_r13_check_flags_a_profile_file_that_still_has_the_placeholder(self):
        self.make_samples()
        environ = self.environ()
        Path(environ["AI_PROFILES_FILE"]).write_text('{"model": "choose-a-model"}')
        code = self.go("check", environ=environ)
        self.assertEqual(code, 1)
        self.assertIn("MISSING  AI profiles hold no choose-a-model", self.output())

    def test_f01_r13_check_says_when_the_whisper_model_is_absent(self):
        self.make_samples()
        environ = self.environ()
        for child in Path(environ["WHISPER_MODELS_DIR"]).iterdir():
            child.rmdir()
        self.assertEqual(self.go("check", environ=environ), 1)
        self.assertIn("MISSING  Whisper model medium.en", self.output())


class ProfilesTest(AcceptCase):
    def test_f01_r13_profiles_replace_the_model_and_refuse_bad_ids(self):
        for bad in ("a b", "", "x" * 81, "a/b"):
            self.assertEqual(self.go("profiles", "--model", bad), 2, bad)
        self.assertEqual(self.go("profiles", "--model", "claude-x"), 0)
        path = self.dir / "ai-profiles.json"
        text = path.read_text()
        self.assertNotIn("choose-a-model", text)
        self.assertIn("claude-x", text)
        self.assertIn("medium.en", text)
        self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)
        self.assertIn(f"AI_PROFILES_FILE={path}", self.output())


class RecordTest(AcceptCase):
    def test_f01_r13_record_validates_and_stores(self):
        self.assertEqual(self.go("record", "9", "pass"), 2)
        self.assertEqual(self.go("record", "2", "maybe"), 2)
        self.assertEqual(self.go("record", "2", "pass", "--value", "x"), 0)
        entry = self.read("records.json")["2"]
        self.assertEqual((entry["result"], entry["value"]), ("PASS", "x"))
        self.assertTrue(entry["at"].endswith("+00:00"))
        self.assertEqual(self.go("record", "cost", "1.80 USD"), 0)
        self.assertEqual(self.read("records.json")["cost"]["value"], "1.80 USD")


class ReportTest(AcceptCase):
    def put(self, name, data):
        self.dir.mkdir(parents=True, exist_ok=True)
        (self.dir / name).write_text(json.dumps(data))

    def full_run(self, auto_result="PASS"):
        self.make_samples()
        write_labels(self.samples / "labels.json", 24, start_s=1.0)
        questions = [question(n, start_ms=n * 1000 + 100) for n in range(1, 41)]
        self.put("baseline.json", {"questions": questions})
        self.put("current.json", {"questions": questions})
        self.put("import.json", {"import_id": "i", "test_1_found": True, "steps": [{"name": "signed in", "seconds": 1.5}]})
        auto = {str(n): {"result": auto_result, "value": f"value {n}", "reason": ""} for n in (4, 5, 6, 7)}
        self.put("auto.json", auto)

    def test_f01_r13_report_exit_codes(self):
        self.full_run()
        (self.samples / "truth.json").write_text(json.dumps({str(n): "answer" for n in range(1, 41)}))
        self.put("records.json", {"1": {"result": "PASS", "value": "", "at": "x"}})
        self.assertEqual(self.go("report"), 0, self.output())
        self.assertNotIn("STOP", self.output())
        self.put("records.json", {"1": {"result": "FAIL", "value": "", "at": "x"}})
        self.out.truncate(0)
        self.out.seek(0)
        self.assertEqual(self.go("report"), 1)
        self.assertIn("STOP. Criterion 1 is not met. Do not open slice 2. Ask the owner", self.output())
        self.put("records.json", {})
        self.assertEqual(self.go("report"), 2)

    def test_f01_r13_report_on_an_empty_run_dir_is_all_waiting(self):
        code = self.go("report")
        self.assertEqual(code, 2)
        self.assertEqual(self.output().count("WAITING ("), 7)
        self.assertNotIn("Traceback", self.output() + self.err.getvalue())
        self.assertEqual(stat.S_IMODE((self.dir / "report.md").stat().st_mode), 0o600)

    def test_f02_r06_without_truth_criterion_2_waits_for_the_owner(self):
        self.full_run()
        self.assertEqual(self.go("report"), 2)
        row = next(line for line in self.output().splitlines() if line.startswith("| 2 "))
        self.assertIn("WAITING", row)
        self.assertIn("0 hand fixes", row)
        self.go("record", "2", "pass")
        self.go("report")
        row = [line for line in self.output().splitlines() if line.startswith("| 2 ")][-1]
        self.assertTrue(row.endswith("| PASS |"))
        self.go("record", "2", "fail")
        self.go("report")
        self.assertTrue([line for line in self.output().splitlines() if line.startswith("| 2 ")][-1].endswith("| FAIL |"))

    def test_f02_r06_truth_file_decides_criterion_2(self):
        self.full_run()
        truth = {str(n): "answer" for n in range(1, 41)}
        (self.samples / "truth.json").write_text(json.dumps(truth))
        self.go("report")
        self.assertIn("40/40 right", self.output())
        truth["3"] = "nothing"
        (self.samples / "truth.json").write_text(json.dumps(truth))
        self.out.truncate(0)
        self.out.seek(0)
        self.assertEqual(self.go("report"), 1)
        row = next(line for line in self.output().splitlines() if line.startswith("| 2 "))
        self.assertTrue(row.endswith("| FAIL |"))
        self.assertIn("wrong [3]", row)

    def test_f01_r17_share_below_ninety_percent_fails(self):
        self.full_run()
        labels = {str(n): {"audio": f"audio{(n - 1) % 4 + 1}.mp3", "start_s": float(n)} for n in range(1, 21)}
        for n in range(1, 4):
            labels[str(n)]["start_s"] = 500.0
        (self.samples / "labels.json").write_text(json.dumps(labels))
        self.assertEqual(self.go("report"), 1)
        row = next(line for line in self.output().splitlines() if line.startswith("| 3 "))
        self.assertTrue(row.endswith("| FAIL |"))
        self.assertIn("17/20", row)
        self.assertIn("STOP. Criterion 3", self.output())

    def test_f01_r17_criterion_3_is_judged_on_the_baseline_not_on_the_fixed_draft(self):
        self.full_run()
        bad = [question(n, start_ms=900_000) for n in range(1, 41)]
        self.put("baseline.json", {"questions": bad})
        self.assertEqual(self.go("report"), 1)
        row = next(line for line in self.output().splitlines() if line.startswith("| 3 "))
        self.assertTrue(row.endswith("| FAIL |"))

    def test_f01_r13_a_failed_import_without_test_1_is_a_fail_of_criterion_1(self):
        self.put("import.json", {"test_1_found": False, "tests_found": [2]})
        self.assertEqual(self.go("report"), 1)
        row = next(line for line in self.output().splitlines() if line.startswith("| 1 "))
        self.assertTrue(row.endswith("| FAIL |"))
        self.assertIn("[2]", row)

    def test_f02_r06_an_owner_fail_beats_a_green_machine_row(self):
        self.full_run()
        self.put("records.json", {"4": {"result": "FAIL", "value": "saw lost answer", "at": "x"}})
        self.assertEqual(self.go("report"), 1)

    def test_f01_r13_cost_footer_is_shown(self):
        self.go("record", "cost", "1.80 USD")
        self.go("report")
        self.assertIn("1.80 USD", self.output())


class ImportTest(AcceptCase):
    def setUp(self):
        super().setUp()
        self.start_stack()
        self.make_samples()

    def test_f01_r13_import_refuses_without_live_flag(self):
        self.assertEqual(self.go("import"), 2)
        self.assertEqual(self.stack.requests, [])
        self.assertIn("--live", self.err.getvalue())

    def test_f01_r13_import_refuses_non_loopback_gateway(self):
        environ = self.environ(GATEWAY_URL="http://example.com")
        self.assertEqual(self.go("import", "--live", environ=environ), 2)
        self.assertEqual(self.stack.requests, [])

    def test_f01_r13_import_refuses_when_the_check_has_a_missing_item(self):
        environ = self.environ()
        del environ["ANTHROPIC_API_KEY"]
        self.assertEqual(self.go("import", "--live", environ=environ), 2)
        self.assertEqual(self.stack.requests, [])
        self.assertIn("ANTHROPIC_API_KEY", self.err.getvalue())

    def test_f01_r13_import_does_not_pay_twice(self):
        self.dir.mkdir(parents=True)
        (self.dir / "import.json").write_text("{}")
        self.assertEqual(self.go("import", "--live"), 2)
        self.assertIn("--again", self.err.getvalue())
        self.assertEqual(self.stack.requests, [])
        self.assertEqual(self.go("import", "--live", "--again"), 0, self.err.getvalue())
        self.assertTrue(self.stack.requests)

    def test_f01_r13_import_drives_the_steps_in_order(self):
        code = self.go("import", "--live")
        self.assertEqual(code, 0, self.err.getvalue() + self.output())
        creates = self.stack.find("POST", "/api/v1/uploads")
        creates = [r for r in creates if not r["path"].endswith("/complete")]
        names = [r["body"]["filename"] for r in creates]
        self.assertEqual(names, ["book.pdf", "t1_audio1.mp3", "t1_audio2.mp3", "t1_audio3.mp3", "t1_audio4.mp3"])
        self.assertEqual(len(self.stack.find("PUT", "/s3/")), 5)
        made = self.stack.find("POST", "/api/v1/imports")
        made = [r for r in made if r["path"] == "/api/v1/imports"]
        self.assertEqual(len(made), 1)
        self.assertEqual(made[0]["body"]["kind"], "book")
        self.assertEqual(len(made[0]["body"]["file_ids"]), 5)
        self.assertEqual(self.stack.find("POST", "select-tests")[0]["body"], {"tests": [1]})
        rows = self.stack.find("PUT", "/audio-map")[0]["body"]["items"]
        self.assertEqual([(r["test"], r["part"]) for r in rows], [(1, 1), (1, 2), (1, 3), (1, 4)])
        order = [r["path"] for r in self.stack.requests if r["method"] in ("POST", "PUT") and "/s3/" not in r["path"] and "mailpit" not in r["path"]]
        self.assertLess(order.index("/api/v1/imports"), order.index("/api/v1/imports/import-1/select-tests"))
        self.assertLess(order.index("/api/v1/imports/import-1/select-tests"), order.index("/api/v1/imports/import-1/audio-map"))
        for request in self.stack.requests:
            if request["method"] in ("POST", "PUT") and "/api/" in request["path"]:
                headers = {k.lower(): v for k, v in request["headers"].items()}
                self.assertEqual(headers.get("x-requested-with"), "ielts-web", request["path"])
                self.assertTrue(headers.get("idempotency-key"), request["path"])
        keys = [r["headers"]["Idempotency-Key"] for r in self.stack.requests if r["method"] == "POST" and "/api/" in r["path"] and "auth" not in r["path"]]
        self.assertEqual(len(keys), len(set(keys)))
        self.assertTrue((self.dir / "baseline.json").exists())
        self.assertEqual(len(self.read("baseline.json")["questions"]), 40)
        info = self.read("import.json")
        self.assertEqual(info["questions"], 40)
        self.assertIn("tests_detected", " ".join(s["name"] for s in info["steps"]))
        self.assertIn("state preview", self.output())
        self.assertIn("Do NOT press Finish", self.output())
        self.assertIn(self.stack.base + "/mailpit", self.output())
        self.assertIn("accept measure", self.output())
        self.assertNotIn("/s3/", self.output())
        self.assertGreaterEqual(self.clock.slept.count(accept.POLL_SECONDS), 5)

    def test_f01_r13_import_skips_the_audio_map_when_already_confirmed(self):
        self.stack.audio_map_confirmed = True
        self.assertEqual(self.go("import", "--live"), 0)
        self.assertEqual(self.stack.find("PUT", "/audio-map"), [])

    def test_f01_r13_import_stops_on_failed_step_without_retry(self):
        self.stack.states = ["uploaded", "tests_detected", "tests_selected", "failed"]
        code = self.go("import", "--live")
        self.assertEqual(code, 1)
        self.assertIn("recognized", self.output())
        self.assertIn("AI_PROVIDER_DOWN", self.output())
        self.assertEqual(self.stack.find("POST", "retry"), [])
        self.assertFalse((self.dir / "baseline.json").exists())
        self.assertIn("stopped", self.read("import.json"))

    def test_f01_r13_import_without_test_1_reports_fail(self):
        self.stack.detected = [{"n": 2, "printed_page": 9, "skills": ["listening"], "audio_matched": False}]
        self.stack.states = ["uploaded", "tests_detected"]
        code = self.go("import", "--live")
        self.assertEqual(code, 1)
        self.assertEqual(self.read("import.json")["test_1_found"], False)
        self.assertEqual(self.stack.find("POST", "select-tests"), [])
        self.assertIn("Criterion 1 FAIL", self.output())

    def test_f01_r13_otp_rate_limit_waits_then_continues(self):
        self.stack.otp_answers = [429, 202]
        before = self.clock.now
        self.assertEqual(self.go("import", "--live"), 0, self.err.getvalue())
        self.assertGreaterEqual(self.clock.now - before, 60)
        self.assertEqual(len(self.stack.find("POST", "/api/v1/auth/otp")) - len(self.stack.find("POST", "/otp/verify")), 2)

    def test_f01_r13_run_files_hold_no_book_text(self):
        self.assertEqual(self.go("import", "--live"), 0)
        self.assertEqual(self.go("measure"), 0, self.err.getvalue())
        self.go("report")
        self.go("record", "1", "pass")
        files = [p for p in self.dir.rglob("*") if p.is_file()]
        self.assertIn("session.json", [p.name for p in files])
        for path in files:
            text = path.read_text()
            for private in PRIVATE_STRINGS:
                self.assertNotIn(private, text, path.name)
            if path.name != "session.json":
                self.assertNotIn(COOKIE_VALUE, text, path.name)
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600, path.name)
        self.assertNotIn(COOKIE_VALUE, self.output() + self.err.getvalue())
        self.assertIn(COOKIE_VALUE, (self.dir / "session.json").read_text())
        self.assertEqual(stat.S_IMODE(self.dir.stat().st_mode), 0o700)

    def test_f01_r13_import_again_keeps_the_old_baseline(self):
        self.assertEqual(self.go("import", "--live"), 0)
        first = (self.dir / "baseline.json").read_bytes()
        self.stack.state_calls = 0
        self.assertEqual(self.go("import", "--live", "--again"), 0)
        archived = list((self.dir / "previous").rglob("baseline.json"))
        self.assertEqual(len(archived), 1)
        self.assertEqual(archived[0].read_bytes(), first)

    def test_f01_r13_import_renews_the_session_and_keeps_the_newest_cookies(self):
        self.stack.rotating = True
        self.stack.expire_every = 4
        self.assertEqual(self.go("import", "--live"), 0, self.err.getvalue() + self.output())
        self.assertGreaterEqual(self.stack.issued, 3)
        self.assertEqual(self.stack.reused, 0)
        self.assertEqual(len(self.stack.refresh_values), self.stack.issued - 1)
        self.assertEqual(len(set(self.stack.refresh_values)), len(self.stack.refresh_values))
        cookies = self.read("session.json")["cookies"]
        self.assertEqual(cookies, {"ielts_at": self.stack.current_at, "ielts_rt": self.stack.current_rt})
        self.assertEqual(stat.S_IMODE((self.dir / "session.json").stat().st_mode), 0o600)

    def test_f01_r13_import_does_not_refresh_when_the_session_is_fine(self):
        self.stack.rotating = True
        self.assertEqual(self.go("import", "--live"), 0, self.err.getvalue())
        self.assertEqual(self.stack.refresh_values, [])

    def test_f01_r13_a_dropped_poll_is_retried(self):
        self.stack.drop_state = 1
        self.assertEqual(self.go("import", "--live"), 0, self.err.getvalue())

    def test_f01_r13_a_failure_after_the_import_exists_keeps_its_id_and_blocks_a_second_payment(self):
        self.stack.drop_state = 100
        self.assertEqual(self.go("import", "--live"), 1)
        self.assertIn("import-1", self.err.getvalue())
        self.assertIn("--again", self.err.getvalue())
        info = self.read("import.json")
        self.assertEqual(info["import_id"], "import-1")
        self.assertEqual(info["email"], self.read("session.json")["email"])
        self.assertIn("stopped", info)
        self.assertEqual(len(self.stack.find("POST", "/api/v1/imports")) - len(self.stack.find("POST", "select-tests")), 1)
        self.stack.requests.clear()
        self.assertEqual(self.go("import", "--live"), 2)
        self.assertIn("--again", self.err.getvalue())
        self.assertEqual(self.stack.requests, [])

    def test_f01_r13_import_json_exists_right_after_the_import_is_created(self):
        self.stack.states = ["uploaded"]
        self.clock.sleep = lambda seconds: (_ for _ in ()).throw(accept.Failure("stop here"))
        self.assertEqual(self.go("import", "--live", environ=self.environ()), 1)
        self.assertEqual(self.read("import.json")["import_id"], "import-1")


class MeasureTest(AcceptCase):
    def setUp(self):
        super().setUp()
        self.start_stack()
        self.make_samples()
        self.assertEqual(self.go("import", "--live"), 0)

    def test_f01_r17_measure_reads_current_and_keeps_baseline(self):
        before = (self.dir / "baseline.json").read_bytes()
        self.assertEqual(self.go("measure"), 0, self.err.getvalue())
        self.stack.section = preview_section([dict(q, accepted=["changed"]) if q["number"] == 3 else q for q in forty()])
        self.assertEqual(self.go("measure"), 0)
        self.assertEqual((self.dir / "baseline.json").read_bytes(), before)
        current = self.read("current.json")["questions"]
        self.assertEqual(current[2]["accepted"], ["changed"])
        self.assertIn("1 answers changed [3]", self.output())
        self.assertIn("Criterion 3, machine marks before your fixes", self.output())

    def test_f01_r13_measure_after_finish_says_so(self):
        self.stack.section_status = [409]
        self.assertEqual(self.go("measure"), 1)
        self.assertIn("before pressing Finish", self.err.getvalue())
        self.assertIn("baseline is kept", self.err.getvalue())
        self.assertNotIn("Traceback", self.err.getvalue())

    def test_f01_r13_measure_signs_in_again_on_401(self):
        self.stack.section_status = [401, 200]
        before = len(self.stack.find("POST", "/otp/verify"))
        reads = len(self.stack.find("GET", "/sections/listening"))
        self.assertEqual(self.go("measure"), 0, self.err.getvalue())
        self.assertEqual(len(self.stack.find("POST", "/otp/verify")) - before, 1)
        self.assertEqual(len(self.stack.find("GET", "/sections/listening")) - reads, 2)

    def test_f01_r13_measure_renews_an_expired_session_without_a_new_code(self):
        self.stack.rotating = True
        self.stack.state_calls = 0
        self.assertEqual(self.go("import", "--live", "--again"), 0, self.err.getvalue())
        self.stack.current_at = None
        issued = self.stack.issued
        verifies = len(self.stack.find("POST", "/otp/verify"))
        self.assertEqual(self.go("measure"), 0, self.err.getvalue())
        self.assertEqual(self.stack.issued, issued + 1)
        self.assertEqual(len(self.stack.find("POST", "/otp/verify")), verifies)
        self.assertEqual(self.stack.reused, 0)
        self.assertEqual(self.read("session.json")["cookies"]["ielts_rt"], self.stack.current_rt)

    def test_f01_r13_measure_signs_in_when_the_refresh_value_is_dead(self):
        self.stack.rotating = True
        self.stack.state_calls = 0
        self.assertEqual(self.go("import", "--live", "--again"), 0, self.err.getvalue())
        self.stack.current_rt = "somebody-else"
        self.stack.current_at = None
        self.assertEqual(self.go("measure"), 0, self.err.getvalue())
        self.assertEqual(self.read("session.json")["cookies"]["ielts_at"], self.stack.current_at)

    def test_f01_r13_the_new_code_is_not_the_old_mail(self):
        old = {"ID": "m1", "Snippet": "Your code is 111111"}
        new = {"ID": "m2", "Snippet": "Your code is 222222"}
        self.stack.mail_batches = [[old], [old], [old], [new, old]]
        self.stack.section_status = [401, 200]
        before = len(self.stack.find("POST", "/otp/verify"))
        self.assertEqual(self.go("measure"), 0, self.err.getvalue())
        verifies = self.stack.find("POST", "/otp/verify")
        self.assertEqual(len(verifies) - before, 1)
        self.assertEqual(verifies[-1]["body"]["code"], "222222")

    def test_f01_r13_measure_without_an_import_says_so(self):
        for name in ("import.json",):
            (self.dir / name).unlink()
        self.assertEqual(self.go("measure"), 1)
        self.assertIn("accept import", self.err.getvalue())


class AutoTest(AcceptCase):
    def make_root(self, cases=44):
        root = Path(self.tmp.name) / "root"
        target = root.joinpath(*accept.SCORING_CASES)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(json.dumps([{"name": str(n)} for n in range(cases)]))
        return root

    def test_f02_r06_auto_reads_playwright_json_by_title(self):
        self.run_fake.e2e_json = passing_e2e()
        self.assertEqual(self.go("auto", "--only", "4,6,7", root=self.make_root()), 0, self.output())
        auto = self.read("auto.json")
        self.assertEqual([auto[k]["result"] for k in "467"], ["PASS"] * 3)
        self.assertIn("known open bug, skipped: 1", auto["4"]["value"])
        self.assertIn("api 5/5 passed", auto["6"]["value"])
        self.assertIn("measured on the AI-written test", auto["6"]["value"])
        command = next(c for c in self.run_fake.calls if c[0] == "flock")
        self.assertEqual(command[1], accept.DOCKER_TEST_LOCK)
        self.assertIn("--reporter=list,json", command)

    def test_f02_r06_auto_red_test_is_fail_with_title(self):
        self.run_fake.e2e_json = passing_e2e([spec("f10_api_broken_case", "api", "unexpected")])
        self.run_fake.e2e_code = 1
        self.assertEqual(self.go("auto", "--only", "4,6,7", root=self.make_root()), 1)
        auto = self.read("auto.json")
        self.assertEqual(auto["6"]["result"], "FAIL")
        self.assertIn("f10_api_broken_case", auto["6"]["value"])
        self.assertIn("api 5/6 passed", auto["6"]["value"])
        self.assertEqual(auto["7"]["result"], "FAIL")
        self.assertEqual(auto["4"]["result"], "PASS")

    def test_f02_r06_auto_fixme_does_not_fail_criterion_4_but_a_red_network_test_does(self):
        specs = [spec(t, "browser", "unexpected" if i == 0 else "expected") for i, t in enumerate(accept.NETWORK_CUT_TITLES)]
        specs.append(spec(accept.FULL_FLOW_TITLE, "browser"))
        specs += [spec("f10_a", "api")]
        self.run_fake.e2e_json = {"suites": [{"specs": specs}]}
        self.go("auto", "--only", "4", root=self.make_root())
        auto = self.read("auto.json")
        self.assertEqual(auto["4"]["result"], "FAIL")
        self.assertIn(accept.NETWORK_CUT_TITLES[0], auto["4"]["value"])

    def test_f02_r06_auto_dirty_tree_waits(self):
        self.run_fake.git_output = " M scripts/learn.py\n"
        self.run_fake.e2e_json = passing_e2e()
        self.assertEqual(self.go("auto", "--only", "7", root=self.make_root()), 0)
        self.assertEqual(self.read("auto.json")["7"]["result"], "WAITING")
        self.assertIn("commit or stash", self.read("auto.json")["7"]["reason"])
        self.assertFalse([c for c in self.run_fake.calls if c[0] == "flock"])

    def test_f02_r06_auto_dirty_tree_blocks_only_criterion_7(self):
        self.run_fake.git_output = " M scripts/learn.py\n"
        self.run_fake.e2e_json = passing_e2e()
        self.go("auto", "--only", "4,6,7", root=self.make_root())
        auto = self.read("auto.json")
        self.assertEqual([auto[k]["result"] for k in "467"], ["PASS", "PASS", "WAITING"])
        self.assertTrue([c for c in self.run_fake.calls if c[0] == "flock"])

    def test_f02_r06_auto_drops_key_variables_from_the_child_environment(self):
        self.run_fake.e2e_json = passing_e2e()
        environ = self.environ(OPENAI_API_KEY="sk-x", X_TOKEN="t", DB_PASSWORD="p", LEARN_IELTS_AUTO="1", KEEP_ME="yes")
        self.go("auto", "--only", "4,5,6,7", environ=environ, root=self.make_root())
        for program in ("flock", "cargo"):
            env = self.run_fake.env_of[program]
            for name in ("ANTHROPIC_API_KEY", "OPENAI_API_KEY", "X_TOKEN", "DB_PASSWORD", "AI_MEDIA_MODE", "AI_PROFILES_FILE", "WHISPER_COMMAND", "WHISPER_MODELS_DIR", "LEARN_IELTS_AUTO"):
                self.assertNotIn(name, env, f"{program} {name}")
            self.assertEqual(env["KEEP_ME"], "yes")
            self.assertEqual(env["LEARN_IELTS_SLOT"] if program == "flock" else "2", "2")

    def test_f02_r06_auto_scoring_counts_cases(self):
        self.assertEqual(self.go("auto", "--only", "5", root=self.make_root(44)), 0)
        self.assertEqual(self.read("auto.json")["5"]["result"], "PASS")
        self.assertIn("44 cases", self.read("auto.json")["5"]["value"])
        self.assertEqual(self.run_fake.calls[0], ["cargo", "test", "-p", "practice", "--test", "t1_54_scoring"])
        self.assertEqual(self.go("auto", "--only", "5", root=self.make_root(39)), 1)
        self.assertEqual(self.read("auto.json")["5"]["result"], "FAIL")

    def test_f02_r06_auto_scoring_red_test_is_fail(self):
        self.run_fake.cargo_output = "test result: FAILED. 5 passed; 1 failed; 0 ignored"
        self.run_fake.cargo_code = 101
        self.assertEqual(self.go("auto", "--only", "5", root=self.make_root()), 1)
        self.assertIn("1 failed", self.read("auto.json")["5"]["value"])

    def test_f02_r06_auto_only_five_does_not_start_the_stack(self):
        self.go("auto", "--only", "5", root=self.make_root())
        self.assertFalse([c for c in self.run_fake.calls if c[0] in ("flock", "git")])

    def test_f02_r06_auto_keeps_earlier_results_when_a_subset_runs(self):
        self.run_fake.e2e_json = passing_e2e()
        self.go("auto", "--only", "4,6", root=self.make_root())
        self.go("auto", "--only", "5", root=self.make_root())
        auto = self.read("auto.json")
        self.assertEqual({k for k in auto if k.isdigit()}, {"4", "5", "6"})

    def test_f03_r08_auto_command_missing_is_waiting(self):
        self.run_fake.missing = {"flock"}
        self.assertEqual(self.go("auto", "--only", "4,6,7", root=self.make_root()), 0)
        auto = self.read("auto.json")
        for key in "467":
            self.assertEqual(auto[key]["result"], "WAITING")
            self.assertIn("flock", auto[key]["reason"])

    def test_f03_r08_auto_missing_browser_is_waiting_not_fail(self):
        failing = [spec(t, "browser", "unexpected", "Executable doesn't exist at /x/chrome") for t in accept.NETWORK_CUT_TITLES]
        self.run_fake.e2e_json = {"suites": [{"specs": failing + [spec("f10_a", "api")]}]}
        self.run_fake.e2e_code = 1
        self.go("auto", "--only", "4,6,7", root=self.make_root())
        self.assertEqual(self.read("auto.json")["4"]["result"], "WAITING")

    def test_f02_r06_auto_without_a_result_file_is_waiting(self):
        self.run_fake.e2e_json = None
        self.run_fake.e2e_code = 3
        self.go("auto", "--only", "4,6,7", root=self.make_root())
        self.assertEqual(self.read("auto.json")["6"]["result"], "WAITING")

    def test_f02_r06_auto_rejects_a_bad_only_list(self):
        self.assertEqual(self.go("auto", "--only", "3"), 2)
        self.assertEqual(self.go("auto", "--only", "x"), 2)


class DispatchTest(AcceptCase):
    def test_f01_r13_learn_dispatches_accept(self):
        deps = learn.Deps(
            out=self.out,
            err=self.err,
            environ={"LEARN_IELTS_SLOT": "2", "LEARN_IELTS_ACCEPT_DIR": str(self.dir)},
        )
        self.assertEqual(learn.main(["accept", "report"], deps), 2)
        self.assertEqual(self.output().count("WAITING ("), 7)

    def test_f01_r13_accept_without_a_step_is_a_usage_error(self):
        self.assertEqual(self.go("nothing"), 2)
        self.assertEqual(self.go("report", "extra"), 2)
        self.assertIn("accept <step>", self.err.getvalue())

    def test_f01_r13_accept_is_listed_in_the_usage(self):
        self.assertIn("accept", learn.USAGE)
        self.assertIn(os.path.basename(accept.__file__), os.listdir(SCRIPTS))


if __name__ == "__main__":
    unittest.main()
