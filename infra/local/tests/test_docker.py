"""Tests that start real stacks. They use slots 8 and 9 only."""

import io
import json
import smtplib
import socket
import subprocess
import sys
import unittest
import urllib.error
import urllib.request
import uuid
import xml.etree.ElementTree as ElementTree
from email.message import EmailMessage
from pathlib import Path

LOCAL = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LOCAL))
import slot  # noqa: E402

A, B = 8, 9
HTTP_TIMEOUT = 10
DOCKER_TIMEOUT = 300


def docker_available():
    try:
        done = subprocess.run(["docker", "info"], capture_output=True, timeout=30)
    except (FileNotFoundError, subprocess.TimeoutExpired):
        return False
    return done.returncode == 0


def container_names():
    done = subprocess.run(
        ["docker", "ps", "--format", "{{.Names}}"], capture_output=True, text=True, timeout=30, check=True
    )
    return sorted(n for n in done.stdout.split() if not n.startswith("learn-ielts-s"))


def run(command, number):
    out, err = io.StringIO(), io.StringIO()
    deps = slot.Deps(out=out, err=err)
    code = slot.main([command, str(number)], deps)
    return code, out.getvalue(), err.getvalue()


def compose(number, *args):
    return slot.run_compose(number, list(args), slot.Deps(), timeout=DOCKER_TIMEOUT)


def psql(number, database, sql):
    done = compose(
        number, "exec", "-T", "postgres", "psql", "-U", "learn_ielts", "-d", database, "-tA", "-c", sql
    )
    if done.returncode != 0:
        raise AssertionError(done.stderr)
    return done.stdout.strip()


def http(method, url, body=None):
    request = urllib.request.Request(url, data=body, method=method)
    try:
        with urllib.request.urlopen(request, timeout=HTTP_TIMEOUT) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


def bucket_names(base):
    status, body = http("GET", base + "/")
    assert status == 200, status
    return sorted(
        element.text for element in ElementTree.fromstring(body).iter() if element.tag.endswith("}Name")
    )


def project_container_ids(number):
    return compose(number, "ps", "-a", "-q").stdout.split()


@unittest.skipUnless(docker_available(), "Docker is not available on this machine")
class DockerStackTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.before = container_names()

    @classmethod
    def tearDownClass(cls):
        for number in (A, B):
            run("down", number)
        assert container_names() == cls.before, "unrelated containers changed"

    def up_both(self):
        for number in (A, B):
            code, _, err = run("up", number)
            self.assertEqual(code, 0, err)

    def test_two_slots_start_and_are_ready(self):
        self.up_both()
        for number in (A, B):
            code, out, _ = run("status", number)
            self.assertEqual(code, 0, out)

    def test_second_up_changes_nothing(self):
        code, _, err = run("up", A)
        self.assertEqual(code, 0, err)
        first = sorted(project_container_ids(A))
        code, _, err = run("up", A)
        self.assertEqual(code, 0, err)
        self.assertEqual(sorted(project_container_ids(A)), first)
        self.assertEqual(len(first), 4)

    def test_postgres_is_isolated_between_slots(self):
        self.up_both()
        table = "t_" + uuid.uuid4().hex[:10]
        names_a = slot.names(A)
        psql(A, names_a["database"], f"CREATE TABLE {table} (id int)")
        found_a = psql(A, names_a["database"], f"SELECT to_regclass('{table}')")
        found_b = psql(B, slot.names(B)["database"], f"SELECT to_regclass('{table}')")
        self.assertEqual(found_a, table)
        self.assertEqual(found_b, "")
        tables = psql(
            A,
            names_a["test_database"],
            "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public'",
        )
        self.assertEqual(tables, "0")

    def test_s3_is_isolated_between_slots(self):
        self.up_both()
        key = "obj-" + uuid.uuid4().hex[:10]
        bucket = slot.names(A)["bucket"]
        base_a = f"http://127.0.0.1:{slot.ports(A)['s3']}"
        base_b = f"http://127.0.0.1:{slot.ports(B)['s3']}"
        status, _ = http("PUT", f"{base_a}/{bucket}/{key}", b"hello")
        self.assertIn(status, (200, 201))
        status, body = http("GET", f"{base_a}/{bucket}/{key}")
        self.assertEqual((status, body), (200, b"hello"))
        status, _ = http("GET", f"{base_b}/{bucket}/{key}")
        self.assertEqual(status, 404)
        for number, base in ((A, base_a), (B, base_b)):
            own = slot.names(number)
            self.assertEqual(bucket_names(base), sorted([own["bucket"], own["test_bucket"]]))
        status, _ = http("GET", f"{base_b}/{bucket}")
        self.assertEqual(status, 404)

    def test_nats_jetstream_is_on_and_separate(self):
        self.up_both()
        base_a = f"http://127.0.0.1:{slot.ports(A)['nats_monitor']}"
        base_b = f"http://127.0.0.1:{slot.ports(B)['nats_monitor']}"
        status, body = http("GET", f"{base_a}/jsz")
        self.assertEqual(status, 200)
        jetstream = json.loads(body)
        self.assertIsNot(jetstream.get("disabled"), True)
        self.assertTrue(jetstream["config"]["store_dir"].startswith("/data"), jetstream["config"])
        name_a = json.loads(http("GET", f"{base_a}/varz")[1])["server_name"]
        name_b = json.loads(http("GET", f"{base_b}/varz")[1])["server_name"]
        self.assertNotEqual(name_a, name_b)

    def test_mail_is_isolated_between_slots(self):
        self.up_both()
        subject = "mail-" + uuid.uuid4().hex[:10]
        message = EmailMessage()
        message["From"] = "a@example.invalid"
        message["To"] = "b@example.invalid"
        message["Subject"] = subject
        message.set_content("hello")
        with smtplib.SMTP("127.0.0.1", slot.ports(A)["smtp"], timeout=HTTP_TIMEOUT) as client:
            client.send_message(message)
        mine = http("GET", f"http://127.0.0.1:{slot.ports(A)['mailpit']}/api/v1/messages")[1]
        other = http("GET", f"http://127.0.0.1:{slot.ports(B)['mailpit']}/api/v1/messages")[1]
        self.assertIn(subject, mine.decode())
        self.assertNotIn(subject, other.decode())

    def test_data_survives_down_and_up(self):
        code, _, err = run("up", A)
        self.assertEqual(code, 0, err)
        table = "keep_" + uuid.uuid4().hex[:10]
        database = slot.names(A)["database"]
        psql(A, database, f"CREATE TABLE {table} (v text); INSERT INTO {table} VALUES ('kept')")
        self.assertEqual(run("down", A)[0], 0)
        self.assertEqual(project_container_ids(A), [])
        code, _, err = run("up", A)
        self.assertEqual(code, 0, err)
        self.assertEqual(psql(A, database, f"SELECT v FROM {table}"), "kept")

    def test_unrelated_containers_untouched(self):
        self.up_both()
        self.assertEqual(run("down", B)[0], 0)
        self.assertEqual(container_names(), self.before)

    def test_port_taken_by_stranger_leaves_nothing_running(self):
        self.assertEqual(run("down", B)[0], 0)
        holder = socket.socket()
        self.addCleanup(holder.close)
        holder.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        holder.bind(("127.0.0.1", slot.ports(B)["s3"]))
        holder.listen()
        code, _, err = run("up", B)
        self.assertEqual(code, 1)
        self.assertIn(str(slot.ports(B)["s3"]), err)
        self.assertEqual(project_container_ids(B), [])


if __name__ == "__main__":
    unittest.main()
