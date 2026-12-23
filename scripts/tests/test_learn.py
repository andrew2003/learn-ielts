import io
import json
import socket
import subprocess
import sys
import tempfile
import unittest
from collections import namedtuple
from unittest import mock
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
ROOT = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
import learn  # noqa: E402

Usage = namedtuple("Usage", "total used free")
PLENTY = Usage(100 * 1024**3, 0, 50 * 1024**3)
SLOT_PORTS = {15432, 14222, 18222, 19090, 11025, 18025}


class FakeChild:
    _next_pid = 5000

    def __init__(self, cmd, env, log_path, dies_on_poll=None):
        FakeChild._next_pid += 1
        self.pid = FakeChild._next_pid
        self.cmd = cmd
        self.env = env
        self.log_path = log_path
        self.state = None
        self.events = []
        self.polls = 0
        self.dies_on_poll = dies_on_poll

    def poll(self):
        self.polls += 1
        if self.dies_on_poll is not None and self.polls >= self.dies_on_poll and self.state is None:
            self.state = 3
        return self.state

    def terminate(self):
        self.events.append("terminate")
        self.state = -15

    def kill(self):
        self.events.append("kill")
        self.state = -9

    def wait(self, timeout):
        self.events.append("wait")
        return self.state


class Harness:
    def __init__(self, environ=None, step_codes=None, probe=None, port_free=None, docker=True):
        self.out, self.err = io.StringIO(), io.StringIO()
        self.docker_calls = []
        self.steps = []
        self.children = []
        self.step_codes = step_codes or {}
        self.docker = docker
        self.sleeps = 0
        self.now = 0.0
        self.interrupt_after = None
        self.die_child = None
        self.ticks = 0
        self.tmp = tempfile.TemporaryDirectory()
        self.environ = {"LEARN_IELTS_SLOT": "2", "LEARN_IELTS_AUTO": "1", "PATH": "/usr/bin"}
        self.environ.update(environ or {})
        self.probe = probe or (lambda url: True)
        self.port_free = port_free or (lambda port: True)

    def runner(self, cmd, timeout, env=None):
        self.docker_calls.append(list(cmd))
        if not self.docker and cmd[0] == "docker":
            raise FileNotFoundError("docker")
        return subprocess.CompletedProcess(cmd, 0, "somebody", "")

    def run_step(self, cmd, timeout, env):
        index = len(self.steps)
        self.steps.append((list(cmd), env))
        return self.step_codes.get(index, 0)

    def spawn(self, cmd, env, cwd, log_path):
        die = self.die_child if self.die_child and self.die_child in cmd[0] else None
        child = FakeChild(cmd, env, log_path, dies_on_poll=2 if die else None)
        self.children.append(child)
        return child

    def sleep(self, seconds):
        self.sleeps += 1
        self.now += seconds
        if self.interrupt_after is not None and self.sleeps >= self.interrupt_after:
            raise KeyboardInterrupt

    def deps(self):
        return learn.Deps(
            runner=self.runner,
            disk_usage=lambda path: PLENTY,
            port_free=self.port_free,
            probe_http=self.probe,
            out=self.out,
            err=self.err,
            clock=lambda: self.now,
            sleep=self.sleep,
            run_step=self.run_step,
            spawn=self.spawn,
            environ=self.environ,
            root=ROOT,
            log_dir=Path(self.tmp.name),
        )

    def run(self, *argv):
        code = learn.main(list(argv), self.deps())
        return code, self.out.getvalue(), self.err.getvalue()

    def close(self):
        self.tmp.cleanup()


def harness(test, **kwargs):
    h = Harness(**kwargs)
    test.addCleanup(h.close)
    return h


class SlotAndPortsTest(unittest.TestCase):
    def test_t1_06_rejects_bad_slot_and_reserved_slots(self):
        for command in ("dev", "seed"):
            for bad in ("-1", "10", "abc", "", "8", "9"):
                with self.subTest(command=command, slot=bad):
                    h = harness(self, environ={"LEARN_IELTS_SLOT": bad})
                    code, _, err = h.run(command)
                    self.assertEqual(code, 2)
                    self.assertIn("0 to 7", err)
                    self.assertEqual(h.docker_calls, [])
                    self.assertEqual(h.children, [])
                    self.assertEqual(h.steps, [])

    def test_t1_06_app_ports_are_distinct_and_shifted(self):
        seen = []
        for number in range(8):
            ports = learn.app_ports(number)
            self.assertEqual(len(ports), 7)
            for name, base in learn.APP_PORT_BASES.items():
                self.assertEqual(ports[name], base + 100 * number)
            seen.extend(ports.values())
        self.assertEqual(len(seen), 56)
        self.assertEqual(len(set(seen)), 56)
        self.assertTrue(max(seen) <= 65535)
        self.assertFalse(set(seen) & SLOT_PORTS)

    def test_unknown_command_is_usage_error(self):
        h = harness(self)
        code, _, err = h.run("fly")
        self.assertEqual(code, 2)
        self.assertIn("dev", err)
        self.assertEqual(h.run()[0], 2)


class DevTest(unittest.TestCase):
    def test_t1_06_dev_starts_in_order_and_waits_for_health(self):
        h = harness(self)
        h.interrupt_after = 1
        answered = []

        def probe(url):
            answered.append(url)
            return True

        h.probe = probe
        code, out, _ = h.run("dev")
        self.assertEqual(code, 0)
        docker = [c for c in h.docker_calls if c[0] == "docker"]
        self.assertTrue(docker)
        cargo = [c for c in h.docker_calls if c[0] == "cargo"]
        self.assertEqual(len(cargo), 1)
        self.assertEqual(cargo[0][:2], ["cargo", "build"])
        for name in learn.SERVICES:
            self.assertIn(name, cargo[0])
        self.assertLess(h.docker_calls.index(docker[0]), h.docker_calls.index(cargo[0]))
        services = [c for c in h.children if "vite" not in " ".join(c.cmd)]
        self.assertEqual(len(services), 6)
        for child in services:
            name = Path(child.cmd[0]).name
            self.assertEqual(child.env["BIND_ADDR"], f"127.0.0.1:{learn.app_ports(2)[name]}")
            self.assertEqual(child.env["S3_BUCKET"], "learn-ielts-s2-uploads")
            self.assertNotIn("LEARN_IELTS_AUTO", child.env)
        web = [c for c in h.children if "vite" in " ".join(c.cmd)]
        self.assertEqual(len(web), 1)
        self.assertIn("--strictPort", web[0].cmd)
        self.assertEqual(web[0].cmd[web[0].cmd.index("--port") + 1], "5373")
        self.assertIn("http://127.0.0.1:8280/ready", answered)
        self.assertIn("http://127.0.0.1:8281/health", answered)
        self.assertIn("http://127.0.0.1:5373/", answered)
        self.assertIn("ready", out)
        self.assertIn("http://127.0.0.1:8280", out)

    def test_dev_is_ready_only_when_the_gateway_can_check_sign_ins(self):
        h = harness(self)
        h.interrupt_after = 3
        gateway_ready = iter([False, False, True])

        def probe(url):
            if url == "http://127.0.0.1:8280/ready":
                return next(gateway_ready)
            return url != "http://127.0.0.1:8280/health"

        h.probe = probe
        code, out, _ = h.run("dev")
        self.assertEqual(code, 0)
        self.assertIn(learn.READY_LINE, out)
        self.assertEqual(next(gateway_ready, "used up"), "used up")

    def test_learn_py_starts_learning_in_the_dev_stack(self):
        services = list(learn.SERVICES)
        self.assertIn("learning", services)
        self.assertGreater(services.index("learning"), services.index("practice"))
        h = harness(self)
        h.interrupt_after = 1
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        admin_url = learn.slot.service_env(2)["DATABASE_URL"]
        pg = admin_url.split("@")[1]
        by_name = {Path(child.cmd[0]).name: child for child in h.children if "vite" not in " ".join(child.cmd)}
        settings = by_name["learning"].env
        self.assertEqual(settings["DATABASE_URL"], f"postgres://learning:learning_dev@{pg}")
        self.assertEqual(settings["DATABASE_ADMIN_URL"], admin_url)
        self.assertEqual(settings["BIND_ADDR"], "127.0.0.1:8284")

    def test_f02_r18_learning_gets_the_addresses_of_practice_and_content(self):
        h = harness(self)
        h.interrupt_after = 1
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        by_name = {Path(child.cmd[0]).name: child.env for child in h.children if "vite" not in " ".join(child.cmd)}
        self.assertEqual(by_name["learning"]["PRACTICE_URL"], "http://127.0.0.1:8283")
        self.assertEqual(by_name["learning"]["CONTENT_URL"], "http://127.0.0.1:8282")

    def test_scripts_pass_ai_media_url_to_learning(self):
        h = harness(self)
        h.interrupt_after = 1
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        by_name = {Path(child.cmd[0]).name: child.env for child in h.children if "vite" not in " ".join(child.cmd)}
        self.assertEqual(by_name["learning"]["AI_MEDIA_URL"], "http://127.0.0.1:8285")

    def test_scripts_learning_gets_identity_url(self):
        h = harness(self)
        h.interrupt_after = 1
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        by_name = {Path(child.cmd[0]).name: child.env for child in h.children if "vite" not in " ".join(child.cmd)}
        self.assertEqual(by_name["learning"]["IDENTITY_URL"], "http://127.0.0.1:8281")

    def test_t1_15_learn_dev_passes_database_urls(self):
        h = harness(self)
        h.interrupt_after = 1
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        admin_url = learn.slot.service_env(2)["DATABASE_URL"]
        by_name = {Path(child.cmd[0]).name: child for child in h.children if "vite" not in " ".join(child.cmd)}
        identity = by_name["identity"].env
        pg = admin_url.split("@")[1]
        self.assertEqual(identity["DATABASE_URL"], f"postgres://identity:identity_dev@{pg}")
        self.assertEqual(identity["DATABASE_ADMIN_URL"], admin_url)
        self.assertNotIn("learn_ielts:", identity["DATABASE_URL"])
        self.assertEqual(by_name["ai-media"].env["DATABASE_URL"], f"postgres://ai_media:ai_media_dev@{pg}")
        self.assertNotIn("DATABASE_ADMIN_URL", by_name["gateway"].env)
        self.assertEqual(by_name["gateway"].env["DATABASE_URL"], admin_url)

    def test_f01_r13_only_ai_media_gets_the_ai_variables(self):
        ai = {
            "ANTHROPIC_API_KEY": "sk-test-1",
            "AI_MEDIA_MODE": "live",
            "WHISPER_COMMAND": "whisper-cli",
            "OPENAI_API_KEY": "sk-test-2",
        }
        h = harness(self, environ=ai)
        h.interrupt_after = 1
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        seen = {Path(child.cmd[0]).name: child.env for child in h.children if "vite" not in " ".join(child.cmd)}
        seen["web"] = next(child.env for child in h.children if "vite" in " ".join(child.cmd))
        for name, value in ai.items():
            self.assertEqual(seen["ai-media"][name], value)
        for service in ("gateway", "identity", "content", "practice", "learning", "web"):
            for name in ai:
                self.assertNotIn(name, seen[service], f"{service} {name}")
        for name in ai:
            self.assertNotIn(name, learn.e2e_environment(2, h.deps()))

    def test_f03_r17_ai_media_gets_the_address_of_content(self):
        h = harness(self)
        h.interrupt_after = 1
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        by_name = {Path(child.cmd[0]).name: child.env for child in h.children if "vite" not in " ".join(child.cmd)}
        self.assertEqual(by_name["ai-media"]["CONTENT_URL"], "http://127.0.0.1:8282")
        self.assertEqual(by_name["ai-media"]["CONTENT_URL"], by_name["content"]["CONTENT_URL"])

    def test_t1_16_dev_env_has_service_urls(self):
        h = harness(self)
        h.interrupt_after = 1
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        self.assertEqual(len(h.children), 7)
        expected = {
            "GATEWAY_URL": "http://127.0.0.1:8280",
            "IDENTITY_URL": "http://127.0.0.1:8281",
            "CONTENT_URL": "http://127.0.0.1:8282",
            "PRACTICE_URL": "http://127.0.0.1:8283",
            "LEARNING_URL": "http://127.0.0.1:8284",
            "AI_MEDIA_URL": "http://127.0.0.1:8285",
            "WEB_URL": "http://127.0.0.1:5373",
        }
        for child in h.children:
            for name, url in expected.items():
                self.assertEqual(child.env[name], url, f"{name} of {child.cmd[0]}")

    def test_t1_06_dev_port_taken_starts_nothing(self):
        holder = socket.socket()
        self.addCleanup(holder.close)
        holder.bind(("127.0.0.1", 0))
        holder.listen(1)
        taken = holder.getsockname()[1]
        h = harness(self, port_free=lambda port: port != taken)
        original = learn.app_ports
        learn.app_ports = lambda number: {**original(number), "gateway": taken}
        self.addCleanup(setattr, learn, "app_ports", original)
        code, _, err = h.run("dev")
        self.assertEqual(code, 1)
        self.assertIn(str(taken), err)
        self.assertEqual(h.children, [])
        self.assertEqual(h.docker_calls, [])

    def test_t1_06_dev_stops_every_child_on_interrupt_and_on_child_death(self):
        h = harness(self)
        h.interrupt_after = 3
        code, _, _ = h.run("dev")
        self.assertEqual(code, 0)
        self.assertEqual(len(h.children), 7)
        for child in h.children:
            self.assertIn("terminate", child.events)
            self.assertIsNotNone(child.state)

        h = harness(self)
        h.die_child = "identity"
        h.interrupt_after = 50
        code, _, err = h.run("dev")
        self.assertEqual(code, 1)
        self.assertIn("identity", err)
        self.assertEqual(len(h.children), 7)
        for child in h.children:
            self.assertIsNotNone(child.state)
            if child.dies_on_poll is None:
                self.assertIn("terminate", child.events)

    def test_dev_kills_a_child_that_ignores_terminate(self):
        h = harness(self)
        h.interrupt_after = 2
        stubborn = []
        original = h.spawn

        def spawn(cmd, env, cwd, log_path):
            child = original(cmd, env, cwd, log_path)
            if not stubborn:
                stubborn.append(child)
                child.terminate = lambda: child.events.append("terminate")
            return child

        h.spawn = spawn
        h.run("dev")
        self.assertIn("kill", stubborn[0].events)

    def test_dev_failed_health_stops_children(self):
        h = harness(self, probe=lambda url: ":82" not in url and ":5373" not in url)
        code, _, err = h.run("dev")
        self.assertEqual(code, 1)
        self.assertIn("did not answer", err)
        for child in h.children:
            self.assertIn("terminate", child.events)


class CheckTest(unittest.TestCase):
    def test_t1_06_check_runs_every_step_and_reports_real_codes(self):
        h = harness(self, step_codes={1: 1, 4: 3})
        code, out, _ = h.run("check")
        self.assertEqual(code, 1)
        total = sum(len(steps) for steps in learn.CHECK_STEPS.values())
        self.assertEqual(len(h.steps), total)
        self.assertRegex(out, r"exit 1")
        self.assertRegex(out, r"exit 3")

    def test_t1_06_check_all_green_exits_zero(self):
        h = harness(self)
        code, out, _ = h.run("check")
        self.assertEqual(code, 0)
        self.assertNotRegex(out, r"exit [1-9]")

    def test_t1_06_check_parts_select_steps(self):
        expected = {
            "rust": ["cargo", "cargo", "cargo"],
            "web": ["pnpm"] * 4,
            "scripts": ["python3"],
            "infra": ["flock"],
        }
        for part, first_words in expected.items():
            with self.subTest(part=part):
                h = harness(self)
                code, _, _ = h.run("check", part)
                self.assertEqual(code, 0)
                self.assertEqual([cmd[0] for cmd, _ in h.steps], first_words)
        h = harness(self)
        code, _, err = h.run("check", "nonsense")
        self.assertEqual(code, 2)
        self.assertEqual(h.steps, [])
        self.assertIn("rust", err)

    def test_t1_06_check_passes_database_urls_and_drops_auto_variable(self):
        h = harness(self)
        h.run("check")
        by_cmd = {" ".join(cmd): env for cmd, env in h.steps}
        cargo_test = by_cmd["cargo test --workspace"]
        self.assertIn("/learn_ielts_s2_test", cargo_test["TEST_DATABASE_URL"])
        self.assertEqual(cargo_test["NATS_URL"], "nats://127.0.0.1:14224")
        scripts = by_cmd["python3 -m unittest discover -s scripts/tests"]
        self.assertNotIn("LEARN_IELTS_AUTO", scripts)
        infra = [env for cmd, env in h.steps if cmd[0] == "flock"][0]
        self.assertNotIn("LEARN_IELTS_AUTO", infra)

    def test_t1_06_check_without_docker_fails_that_step_only(self):
        h = harness(self, docker=False)
        code, out, _ = h.run("check")
        self.assertEqual(code, 1)
        commands = [" ".join(cmd) for cmd, _ in h.steps]
        self.assertNotIn("cargo test --workspace", commands)
        self.assertIn("pnpm test", commands)
        self.assertIn("python3 -m unittest discover -s scripts/tests", commands)
        self.assertIn("cargo clippy --workspace --all-targets -- -D warnings", commands)
        self.assertIn("Docker is not installed", out)

    def test_check_wraps_a_timeout_as_a_failed_step(self):
        h = harness(self)

        def slow(cmd, timeout, env):
            raise subprocess.TimeoutExpired(cmd, timeout)

        h.run_step = slow
        code, out, _ = h.run("check", "scripts")
        self.assertEqual(code, 1)
        self.assertIn("timed out", out)


class SeedTest(unittest.TestCase):
    def load(self):
        return json.loads((ROOT / "tests" / "fixtures" / "seed-users.json").read_text())

    def test_t1_06_seed_file_has_three_distinct_accounts(self):
        data = self.load()
        self.assertEqual(data["label"], "AI composed")
        accounts = data["accounts"]
        self.assertEqual(len(accounts), 3)
        self.assertEqual(learn.validate_seed(data), accounts)
        admin = [a for a in accounts if a["role"] == "admin"]
        learners = [a for a in accounts if a["role"] == "learner"]
        self.assertEqual((len(admin), len(learners)), (1, 2))
        self.assertTrue(all(a["email"].endswith(".test") for a in accounts))
        self.assertNotIn(admin[0]["email"], [a["email"] for a in learners])

    def test_t1_06_seed_rejects_bad_file(self):
        good = self.load()

        def changed(edit):
            data = json.loads(json.dumps(good))
            edit(data)
            return data

        cases = {
            "duplicate email": changed(lambda d: d["accounts"][1].update(email=d["accounts"][0]["email"])),
            "admin with learner role": changed(lambda d: d["accounts"][2].update(role="learner")),
            "missing field": changed(lambda d: d["accounts"][0].pop("locale")),
            "real domain": changed(lambda d: d["accounts"][0].update(email="a@gmail.com")),
            "duplicate key": changed(lambda d: d["accounts"][1].update(key="learner_a")),
            "two accounts": changed(lambda d: d["accounts"].pop()),
            "wrong label": changed(lambda d: d.update(label="real")),
        }
        for name, data in cases.items():
            with self.subTest(name):
                with self.assertRaises(learn.Failure):
                    learn.validate_seed(data)

    def test_t1_06_seed_twice_same_result_and_refuses_remote_database(self):
        h = harness(self)
        first = h.run("seed")
        text = first[1]
        self.assertEqual(first[0], 0)
        self.assertIn("Accounts defined: 3. Stored: 0.", text)
        h2 = harness(self)
        second = h2.run("seed")
        self.assertEqual(first, second)
        self.assertEqual(h.docker_calls, [])

        remote = harness(self, environ={"DATABASE_URL": "postgres://u:p@db.example.com:5432/x"})
        code, _, err = remote.run("seed")
        self.assertEqual(code, 1)
        self.assertIn("127.0.0.1", err)
        self.assertNotIn("example.com", err)


class SimpleCommandsTest(unittest.TestCase):
    def test_stop_only_runs_down(self):
        h = harness(self)
        code, out, _ = h.run("stop")
        self.assertEqual(code, 0)
        self.assertEqual(len(h.docker_calls), 1)
        self.assertIn("down", h.docker_calls[0])
        self.assertNotIn("-v", h.docker_calls[0])
        self.assertIn("Data was kept", out)

    def test_env_prints_service_urls(self):
        h = harness(self)
        code, out, _ = h.run("env")
        self.assertEqual(code, 0)
        self.assertIn("DATABASE_URL=", out)
        self.assertIn("GATEWAY_URL=http://127.0.0.1:8280", out)
        self.assertIn("WEB_URL=http://127.0.0.1:5373", out)

    def test_status_lists_app_ports(self):
        h = harness(self, probe=lambda url: "8281" not in url)
        code, out, _ = h.run("status")
        self.assertEqual(code, 0)
        self.assertRegex(out, r"identity\s+down\s+127\.0\.0\.1:8281")
        self.assertRegex(out, r"gateway\s+up\s+127\.0\.0\.1:8280")

    def test_t1_07_hooks_runs_the_installer(self):
        h = harness(self, step_codes={0: 0})
        code, _, _ = h.run("hooks")
        self.assertEqual(code, 0)
        command = h.steps[0][0]
        self.assertTrue(command[1].endswith("scripts/install_hooks.py"))
        self.assertEqual(len(h.steps), 1)
        h = harness(self, step_codes={0: 1})
        self.assertEqual(h.run("hooks")[0], 1)
        self.assertEqual(h.run("hooks", "extra")[0], 2)


class E2eTest(unittest.TestCase):
    READY = "Logs: /tmp/x\nready (press Ctrl+C to stop)\n"

    def prepare(self, ready_after_sleeps=1, log_text=None, dies_on_poll=None, **kwargs):
        h = harness(self, **kwargs)
        sleeps_seen = []

        def spawn(cmd, env, cwd, log_path):
            child = FakeChild(cmd, env, log_path, dies_on_poll=dies_on_poll)
            h.children.append(child)
            if log_text is not None:
                Path(log_path).write_text(log_text)
            child.write_ready = lambda: Path(log_path).write_text(self.READY)
            return child

        original_sleep = h.sleep

        def sleep(seconds):
            sleeps_seen.append(seconds)
            if ready_after_sleeps is not None and len(sleeps_seen) == ready_after_sleeps:
                h.children[0].write_ready()
            original_sleep(seconds)

        h.spawn = spawn
        h.sleep = sleep
        return h

    def test_e2e_starts_dev_waits_for_the_ready_line_runs_tests_with_the_three_urls_and_stops_dev(self):
        h = self.prepare(ready_after_sleeps=2)
        steps_when_ready = []
        run_step = h.run_step

        def step(cmd, timeout, env):
            steps_when_ready.append(h.sleeps)
            return run_step(cmd, timeout, env)

        h.run_step = step
        code, _, _ = h.run("e2e", "--grep", "wrong")
        self.assertEqual(code, 0)
        self.assertEqual(len(h.children), 1)
        child = h.children[0]
        self.assertEqual(child.cmd[-2:], [str(ROOT / "scripts" / "learn.py"), "dev"])
        self.assertEqual(child.env["LEARN_IELTS_SLOT"], "2")
        self.assertEqual(len(h.steps), 1)
        command, env = h.steps[0]
        self.assertEqual(command, ["pnpm", "--filter", "@learn-ielts/e2e", "e2e", "--grep", "wrong"])
        self.assertEqual(env["GATEWAY_URL"], "http://127.0.0.1:8280")
        self.assertEqual(env["WEB_URL"], "http://127.0.0.1:5373")
        self.assertEqual(env["MAILPIT_URL"], learn.slot.service_env(2)["MAILPIT_URL"])
        self.assertNotIn("LEARN_IELTS_AUTO", env)
        self.assertGreaterEqual(steps_when_ready[0], 2)
        self.assertIn("terminate", child.events)
        self.assertIsNotNone(child.state)

    def test_learn_e2e_passes_the_seed_variables(self):
        h = self.prepare()
        code, _, _ = h.run("e2e")
        self.assertEqual(code, 0)
        _, env = h.steps[0]
        self.assertTrue(env["CONTENT_SEED_BIN"].endswith("/debug/content-seed"), env["CONTENT_SEED_BIN"])
        admin = learn.slot.service_env(2)["DATABASE_URL"]
        port_and_path = admin.split("@", 1)[1]
        self.assertEqual(env["CONTENT_DATABASE_URL"], f"postgres://content:content_dev@{port_and_path}")

    def test_f07_r02_e2e_loads_the_samples_after_the_stack_is_ready(self):
        h = self.prepare(ready_after_sleeps=2)
        order = []

        def samples(number, deps):
            order.append(("samples", number, h.sleeps >= 2, len(h.steps)))
            return 0

        with mock.patch.object(learn, "load_samples", samples):
            code, _, _ = h.run("e2e")
        self.assertEqual(code, 0)
        self.assertEqual(order, [("samples", 2, True, 0)])
        self.assertEqual(len(h.steps), 1)

        failing = self.prepare()
        with mock.patch.object(learn, "load_samples", lambda number, deps: 1):
            code, _, _ = failing.run("e2e")
        self.assertEqual(code, 1)
        self.assertEqual(failing.steps, [])
        self.assertIn("terminate", failing.children[0].events)

    def test_f08_r12_e2e_releases_the_lessons_before_playwright(self):
        h = self.prepare(ready_after_sleeps=2)
        order = []

        def samples(number, deps):
            order.append(("samples", number, len(h.steps)))
            return 0

        def lessons(number, deps, batch="slice-4"):
            order.append(("lessons", number, len(h.steps)))
            return 0

        with mock.patch.object(learn, "load_samples", samples), mock.patch.object(learn, "load_lessons", lessons):
            code, _, _ = h.run("e2e")
        self.assertEqual(code, 0)
        self.assertEqual(order, [("samples", 2, 0), ("lessons", 2, 0)])
        self.assertEqual(len(h.steps), 1)

        failing = self.prepare()
        with mock.patch.object(learn, "load_lessons", lambda number, deps, batch="slice-4": 1):
            code, _, _ = failing.run("e2e")
        self.assertEqual(code, 1)
        self.assertEqual(failing.steps, [])
        self.assertIn("terminate", failing.children[0].events)

    def test_e2e_stops_dev_when_the_tests_fail(self):
        h = self.prepare(step_codes={0: 1})
        code, _, _ = h.run("e2e")
        self.assertEqual(code, 1)
        self.assertIn("terminate", h.children[0].events)

    def test_e2e_returns_the_exit_code_of_the_tests(self):
        h = self.prepare(step_codes={0: 7})
        self.assertEqual(h.run("e2e")[0], 7)

    def test_e2e_stops_dev_on_interrupt(self):
        h = self.prepare()

        def interrupted(cmd, timeout, env):
            raise KeyboardInterrupt

        h.run_step = interrupted
        code, _, _ = h.run("e2e")
        self.assertEqual(code, 130)
        self.assertIn("terminate", h.children[0].events)

    def test_e2e_stops_dev_when_the_tests_time_out(self):
        h = self.prepare()

        def slow(cmd, timeout, env):
            raise subprocess.TimeoutExpired(cmd, timeout)

        h.run_step = slow
        code, _, err = h.run("e2e")
        self.assertEqual(code, 124)
        self.assertIn("1200", err)
        self.assertIn("terminate", h.children[0].events)

    def test_e2e_kills_a_dev_that_ignores_terminate(self):
        h = self.prepare()
        original = h.spawn

        def spawn(cmd, env, cwd, log_path):
            child = original(cmd, env, cwd, log_path)
            child.terminate = lambda: child.events.append("terminate")
            return child

        h.spawn = spawn
        h.run("e2e")
        self.assertIn("kill", h.children[0].events)

    def test_e2e_fails_with_the_log_tail_when_dev_exits_before_ready(self):
        h = self.prepare(
            ready_after_sleeps=None, log_text="Port 8280 (gateway) is already in use\n", dies_on_poll=2
        )
        code, _, err = h.run("e2e")
        self.assertEqual(code, 1)
        self.assertIn("Port 8280 (gateway) is already in use", err)
        self.assertEqual(h.steps, [])

    def test_e2e_gives_up_after_the_start_deadline(self):
        h = self.prepare(ready_after_sleeps=None, log_text="Building the services...\n")
        code, _, err = h.run("e2e")
        self.assertEqual(code, 1)
        self.assertIn("did not become ready", err)
        self.assertIn("Building the services", err)
        self.assertGreaterEqual(h.now, learn.E2E_START_SECONDS)
        self.assertLess(h.now, learn.E2E_START_SECONDS + 5)
        self.assertEqual(h.steps, [])
        self.assertIn("terminate", h.children[0].events)

    def test_e2e_rejects_slot_8_and_9(self):
        for bad in ("8", "9", "x"):
            with self.subTest(slot=bad):
                h = self.prepare(environ={"LEARN_IELTS_SLOT": bad})
                code, _, err = h.run("e2e")
                self.assertEqual(code, 2)
                self.assertIn("0 to 7", err)
                self.assertEqual(h.children, [])
                self.assertEqual(h.steps, [])

    def test_usage_lists_e2e(self):
        h = harness(self)
        _, _, err = h.run()
        self.assertRegex(err, r"(?m)^  e2e\b")

    def test_e2e_is_not_a_part_of_check(self):
        self.assertNotIn("e2e", learn.CHECK_STEPS)


if __name__ == "__main__":
    unittest.main()
