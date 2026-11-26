import io
import re
import socket
import subprocess
import sys
import threading
import unittest
from collections import namedtuple
from pathlib import Path
from unittest import mock

LOCAL = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LOCAL))
import slot  # noqa: E402

GB5 = 5 * 1024**3
Usage = namedtuple("Usage", "total used free")
APP_PORTS = {8080, 8081, 8082, 8083, 8084, 8085, 5173, 5174}
FORBIDDEN_DOWN_ARGS = {"-v", "--volumes", "--rmi", "prune", "rm", "rmi", "system", "volume"}


class FakeRunner:
    def __init__(self, results=None, error=None):
        self.calls = []
        self.results = results or {}
        self.error = error

    def __call__(self, cmd, timeout, env=None):
        self.calls.append(list(cmd))
        if self.error:
            raise self.error
        for key, result in self.results.items():
            if key in cmd:
                return result
        return subprocess.CompletedProcess(cmd, 0, "", "")


def plenty(_path):
    return Usage(100 * 1024**3, 0, 50 * 1024**3)


def make_deps(runner=None, usage=plenty, port_free=lambda port: True, probe=lambda url: True):
    out, err = io.StringIO(), io.StringIO()
    deps = slot.Deps(
        runner=runner or FakeRunner(),
        disk_usage=usage,
        port_free=port_free,
        probe_http=probe,
        out=out,
        err=err,
        sleep=lambda seconds: None,
    )
    return deps, out, err


class SlotNumberTest(unittest.TestCase):
    def test_slot_rejects_invalid_numbers(self):
        for bad in ("-1", "10", "abc", "", "07", " 3"):
            with self.subTest(bad=bad):
                runner = FakeRunner(error=AssertionError("docker must not be called"))
                deps, _, err = make_deps(runner)
                self.assertEqual(slot.main(["up", bad], deps), 2)
                self.assertIn("0 to 9", err.getvalue())
                self.assertEqual(runner.calls, [])

    def test_unknown_command_is_usage_error(self):
        deps, _, err = make_deps()
        self.assertEqual(slot.main(["wipe", "1"], deps), 2)
        self.assertIn("up", err.getvalue())


class PortsAndNamesTest(unittest.TestCase):
    def test_ports_are_distinct_and_off_app_ports(self):
        seen = []
        for n in range(10):
            seen.extend(slot.ports(n).values())
        self.assertEqual(len(seen), 60)
        self.assertEqual(len(set(seen)), 60)
        self.assertTrue(all(p > 10000 for p in seen))
        self.assertFalse(set(seen) & APP_PORTS)

    def test_ports_follow_the_table(self):
        self.assertEqual(
            slot.ports(0),
            {
                "postgres": 15432,
                "nats": 14222,
                "nats_monitor": 18222,
                "s3": 19090,
                "smtp": 11025,
                "mailpit": 18025,
            },
        )
        self.assertEqual(
            slot.ports(7),
            {
                "postgres": 15439,
                "nats": 14229,
                "nats_monitor": 18229,
                "s3": 19097,
                "smtp": 11032,
                "mailpit": 18032,
            },
        )

    def test_names_include_slot(self):
        for n in (0, 9):
            names = slot.names(n)
            self.assertEqual(names["project"], f"learn-ielts-s{n}")
            self.assertEqual(names["database"], f"learn_ielts_s{n}")
            self.assertEqual(names["test_database"], f"learn_ielts_s{n}_test")
            self.assertEqual(names["bucket"], f"learn-ielts-s{n}-uploads")
            self.assertEqual(names["test_bucket"], f"learn-ielts-s{n}-test")


class DiskGuardTest(unittest.TestCase):
    def test_disk_guard_refuses_below_five_gb(self):
        runner = FakeRunner(error=AssertionError("docker must not be called"))
        deps, _, err = make_deps(runner, usage=lambda p: Usage(0, 0, GB5 - 1))
        self.assertEqual(slot.main(["up", "0"], deps), 1)
        text = err.getvalue()
        self.assertIn("nothing was started", text)
        self.assertIn("5 GB", text)
        self.assertIn("4.99 GB free", text)
        self.assertEqual(runner.calls, [])

    def test_disk_guard_allows_exactly_five_gb(self):
        self.assertIsNone(slot.check_disk(lambda p: Usage(0, 0, GB5)))
        self.assertIsNotNone(slot.check_disk(lambda p: Usage(0, 0, GB5 - 1)))

    def test_down_status_env_skip_disk_check(self):
        low = lambda p: Usage(0, 0, 1)  # noqa: E731
        for command in ("down", "status", "env"):
            with self.subTest(command=command):
                deps, _, err = make_deps(usage=low)
                slot.main([command, "0"], deps)
                self.assertNotIn("nothing was started", err.getvalue())


class DockerCallsTest(unittest.TestCase):
    def test_down_never_removes_data(self):
        runner = FakeRunner()
        deps, _, _ = make_deps(runner)
        self.assertEqual(slot.main(["down", "3"], deps), 0)
        self.assertTrue(runner.calls)
        for call in runner.calls:
            self.assertFalse(FORBIDDEN_DOWN_ARGS & set(call), call)
            self.assertIn("down", call)

    def test_every_docker_call_names_the_project(self):
        for command in ("up", "down", "status"):
            runner = FakeRunner()
            deps, _, _ = make_deps(runner)
            slot.main([command, "4"], deps)
            self.assertTrue(runner.calls, command)
            for call in runner.calls:
                index = call.index("-p")
                self.assertEqual(call[index + 1], "learn-ielts-s4", call)
                self.assertIn("-f", call)

    def test_docker_missing_gives_clear_message(self):
        deps, _, err = make_deps(FakeRunner(error=FileNotFoundError("docker")))
        self.assertEqual(slot.main(["up", "0"], deps), 1)
        self.assertIn("Docker is not installed", err.getvalue())
        self.assertNotIn("Traceback", err.getvalue())

    def test_docker_daemon_off_gives_clear_message(self):
        daemon_off = subprocess.CompletedProcess(
            [], 1, "", "Cannot connect to the Docker daemon at unix:///var/run/docker.sock"
        )
        deps, _, err = make_deps(FakeRunner(results={"up": daemon_off, "ps": daemon_off}))
        self.assertEqual(slot.main(["up", "0"], deps), 1)
        self.assertIn("Docker is not running", err.getvalue())
        self.assertNotIn("Traceback", err.getvalue())

    def test_missing_compose_file_gives_clear_message(self):
        deps, _, err = make_deps()
        deps.compose_file = LOCAL / "does-not-exist.yaml"
        self.assertEqual(slot.main(["up", "0"], deps), 1)
        self.assertIn("compose file", err.getvalue())

    def test_readiness_timeout_names_the_part(self):
        runner = FakeRunner()
        deps, _, err = make_deps(runner, probe=lambda url: False)
        ticks = iter(range(0, 10_000, 30))
        deps.clock = lambda: next(ticks)
        self.assertEqual(slot.main(["up", "5"], deps), 1)
        self.assertIn("not ready", err.getvalue())
        self.assertTrue(any("logs" in call for call in runner.calls))

    def test_postgres_readiness_uses_tcp(self):
        runner = FakeRunner()
        deps, _, _ = make_deps(runner)
        slot.postgres_ready(6, deps)
        calls = [call for call in runner.calls if "pg_isready" in call]
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0][calls[0].index("-h") + 1], "127.0.0.1")

    def test_up_prints_ports_and_ready(self):
        deps, out, _ = make_deps()
        self.assertEqual(slot.main(["up", "2"], deps), 0)
        text = out.getvalue()
        self.assertIn("ready", text)
        self.assertIn(str(slot.ports(2)["postgres"]), text)
        self.assertIn("learn_ielts_s2", text)

    def test_status_exit_code_follows_readiness(self):
        deps, out, _ = make_deps()
        self.assertEqual(slot.main(["status", "1"], deps), 0)
        deps, out, _ = make_deps(probe=lambda url: False)
        self.assertEqual(slot.main(["status", "1"], deps), 1)
        self.assertIn("down", out.getvalue())


class PortGuardTest(unittest.TestCase):
    def test_port_taken_stops_before_starting(self):
        listener = socket.socket()
        self.addCleanup(listener.close)
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        taken = listener.getsockname()[1]
        runner = FakeRunner()
        deps, _, err = make_deps(runner)
        deps.port_free = lambda port: slot.port_is_free(port)
        original = slot.ports
        slot.ports = lambda n: {**original(n), "postgres": taken}
        self.addCleanup(setattr, slot, "ports", original)
        self.assertEqual(slot.main(["up", "8"], deps), 1)
        self.assertIn(str(taken), err.getvalue())
        self.assertIn("nothing was started", err.getvalue())
        self.assertFalse([c for c in runner.calls if "up" in c])

    def test_port_check_skipped_when_project_runs(self):
        running = subprocess.CompletedProcess([], 0, "abc123\n", "")
        runner = FakeRunner(results={"ps": running})
        deps, _, _ = make_deps(runner, port_free=lambda port: False)
        self.assertEqual(slot.main(["up", "6"], deps), 0)


class EnvTest(unittest.TestCase):
    def test_env_output_matches_slot(self):
        runner = FakeRunner(error=AssertionError("docker must not be called"))
        deps, out, _ = make_deps(runner)
        self.assertEqual(slot.main(["env", "3"], deps), 0)
        lines = dict(line.split("=", 1) for line in out.getvalue().splitlines())
        p = slot.ports(3)
        self.assertEqual(
            lines["DATABASE_URL"],
            f"postgres://learn_ielts:learn_ielts_dev@127.0.0.1:{p['postgres']}/learn_ielts_s3",
        )
        self.assertTrue(lines["TEST_DATABASE_URL"].endswith("/learn_ielts_s3_test"))
        self.assertEqual(lines["NATS_URL"], f"nats://127.0.0.1:{p['nats']}")
        self.assertEqual(lines["S3_ENDPOINT"], f"http://127.0.0.1:{p['s3']}")
        self.assertEqual(lines["S3_BUCKET"], "learn-ielts-s3-uploads")
        self.assertEqual(lines["S3_TEST_BUCKET"], "learn-ielts-s3-test")
        self.assertEqual(lines["SMTP_HOST"], "127.0.0.1")
        self.assertEqual(lines["SMTP_PORT"], str(p["smtp"]))
        self.assertEqual(lines["MAILPIT_URL"], f"http://127.0.0.1:{p['mailpit']}")
        self.assertEqual(len(lines), 9)
        self.assertEqual(runner.calls, [])


class ComposeFileTest(unittest.TestCase):
    def setUp(self):
        self.text = (LOCAL / "compose.yaml").read_text()

    def test_compose_images_are_pinned(self):
        images = re.findall(r"^\s*image:\s*(\S+)", self.text, re.M)
        self.assertEqual(len(images), 4)
        for image in images:
            self.assertRegex(image, r":v?\d+(\.\d+)*(-alpine)?$", image)
            self.assertNotIn("latest", image)

    def test_compose_ports_are_loopback_only(self):
        published = []
        lines = self.text.splitlines()
        for i, line in enumerate(lines):
            if line.strip() == "ports:":
                indent = len(line) - len(line.lstrip())
                for item in lines[i + 1 :]:
                    if not item.strip().startswith("- ") or len(item) - len(item.lstrip()) <= indent:
                        break
                    published.append(item.strip()[2:].strip("\"'"))
        self.assertEqual(len(published), 6)
        for port in published:
            self.assertTrue(port.startswith("127.0.0.1:"), port)

    def test_compose_healthcheck_uses_tcp(self):
        match = re.search(r'test: \["CMD-SHELL", "([^"]*pg_isready[^"]*)"\]', self.text)
        self.assertIsNotNone(match)
        self.assertRegex(match.group(1), r"-h 127\.0\.0\.1\b")

    def test_compose_mailpit_does_not_check_for_updates_online(self):
        self.assertRegex(self.text, r'MP_DISABLE_VERSION_CHECK:\s*"true"')

    def test_compose_has_no_restart_policy_and_no_latest(self):
        self.assertNotIn("restart:", self.text)
        self.assertNotIn(":latest", self.text)

    def test_compose_has_memory_limits_and_no_secrets(self):
        for limit in ("512m", "128m", "64m"):
            self.assertIn(limit, self.text)
        self.assertNotRegex(self.text, r"(?i)api_key|anthropic")


class OddHttpAnswerTest(unittest.TestCase):
    def test_t1_06_slot_status_odd_http_answer(self):
        server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        server.bind(("127.0.0.1", 0))
        server.listen(5)
        server.settimeout(5)
        port = server.getsockname()[1]
        stop = threading.Event()

        def answer_garbage():
            while not stop.is_set():
                try:
                    conn, _ = server.accept()
                except OSError:
                    return
                with conn:
                    conn.settimeout(2)
                    try:
                        conn.recv(1024)
                        conn.sendall(b"this is not http\r\n\r\n")
                    except OSError:
                        pass

        thread = threading.Thread(target=answer_garbage, daemon=True)
        thread.start()
        self.addCleanup(thread.join, 5)
        self.addCleanup(server.close)
        self.addCleanup(stop.set)
        url = f"http://127.0.0.1:{port}/"
        self.assertFalse(slot.probe_http(url))
        down = subprocess.CompletedProcess([], 1, "", "")
        deps, out, err = make_deps(FakeRunner({"pg_isready": down}), probe=slot.probe_http)
        with mock.patch.object(slot, "health_urls", return_value={"nats": url, "s3": url, "mailpit": url}):
            code = slot.main(["status", "2"], deps)
        self.assertEqual(code, 1)
        self.assertIn("down", out.getvalue())
        self.assertNotIn("Traceback", err.getvalue())


if __name__ == "__main__":
    unittest.main()
