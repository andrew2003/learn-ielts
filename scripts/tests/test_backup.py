import contextlib
import datetime
import fcntl
import hashlib
import io
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import unittest
import urllib.parse
import urllib.request
import uuid
from collections import namedtuple
from pathlib import Path
from unittest import mock

SCRIPTS = Path(__file__).resolve().parents[1]
ROOT = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
import learn  # noqa: E402
import learn_backup as backup  # noqa: E402
from learn_slot import slot  # noqa: E402

Usage = namedtuple("Usage", "total used free")
PLENTY = Usage(100 * 1024**3, 0, 50 * 1024**3)
DUMP = b"MARKER-DUMP-BYTES" * 50
FIXED_NOW = datetime.datetime(2026, 11, 26, 8, 30, 0, tzinfo=datetime.timezone.utc)
HAVE_GPG = shutil.which("gpg") is not None
LOCK_FILE = "/tmp/learn-ielts-docker-tests.lock"
SLOT = 9
HTTP_TIMEOUT = 20
TEMP_DB = "restore_20261126T083000_abcd"


def fake_encrypt(source, out, key_file):
    key = Path(key_file).read_bytes()
    body = Path(source).read_bytes()
    out.write(b"FAKEGPG" + hashlib.sha256(key).digest() + hashlib.sha256(body).digest() + body[::-1])


def fake_decrypt(source, target, key_file):
    raw = Path(source).read_bytes()
    key = Path(key_file).read_bytes()
    head, key_hash, body_hash, body = raw[:7], raw[7:39], raw[39:71], raw[71:][::-1]
    if head != b"FAKEGPG" or key_hash != hashlib.sha256(key).digest() or body_hash != hashlib.sha256(body).digest():
        raise backup.Failure(backup.CANNOT_DECRYPT)
    Path(target).write_bytes(body)


class FakeWorld:
    """Fake Docker, S3 and clock for one backup run."""

    def __init__(self, test, objects=None, real_gpg=False):
        self.out, self.err = io.StringIO(), io.StringIO()
        self.calls = []
        self.sql = []
        self.objects = objects if objects is not None else {"a b/ü.txt": b"hello"}
        self.fail_dump = False
        self.counts = {"public.t": 3, "other.u": 5}
        self.restored = {}
        self.counts_by_database = {}
        self.live_count_fails = False
        self.live_error_text = "psql: error: boom"
        self.dumped = 0
        self.tmp_root = Path(tempfile.mkdtemp(prefix="bk-test-root-"))
        self.dest = Path(tempfile.mkdtemp(prefix="bk-test-dest-"))
        self.keydir = Path(tempfile.mkdtemp(prefix="bk-test-key-"))
        for path in (self.tmp_root, self.dest, self.keydir):
            test.addCleanup(shutil.rmtree, path, True)
        self.key = self.keydir / "key"
        backup.write_new_key(self.key)
        self.same_device = False
        self.real_gpg = real_gpg

    def runner(self, cmd, timeout, env=None):
        return self.run_io(cmd, timeout, env)

    def run_io(self, cmd, timeout, env=None, stdin=None, stdout=None):
        self.calls.append(list(cmd))
        done = subprocess.CompletedProcess(cmd, 0, "", "")
        if "--status" in cmd:
            done.stdout = "container\n"
        elif "pg_dump" in cmd:
            self.dumped += 1
            if self.fail_dump:
                done.returncode, done.stderr = 1, "pg_dump: boom"
            else:
                stdout.write(DUMP)
        elif "pg_restore" in cmd:
            self.restored[cmd[cmd.index("-d") + 1]] = stdin.read()
        elif "-c" in cmd:
            sql = cmd[cmd.index("-c") + 1]
            self.sql.append(sql)
            if "query_to_xml" in sql:
                database = cmd[cmd.index("-d") + 1]
                if self.live_count_fails and database == slot.names(SLOT)["database"] and self.restored:
                    done.returncode, done.stderr = 1, self.live_error_text
                    return done
                counts = self.counts_by_database.get(database, self.counts)
                rows = (name.split(".") + [str(count)] for name, count in counts.items())
                done.stdout = "".join("\t".join(row) + "\n" for row in rows)
        return done

    def http_get(self, url, timeout):
        items = "".join(f"<Contents><Key>{urllib.parse.quote(k)}</Key></Contents>" for k in self.objects)
        return (
            '<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">'
            f"<EncodingType>url</EncodingType><IsTruncated>false</IsTruncated>{items}</ListBucketResult>"
        ).encode()

    def http_download(self, url, timeout, sink):
        key = urllib.parse.unquote(urllib.parse.urlparse(url).path.split("/", 2)[2])
        sink.write(self.objects[key])

    def deps(self):
        return backup.BackupDeps(
            slot=slot.Deps(
                runner=self.runner,
                disk_usage=lambda path: PLENTY,
                out=self.out,
                err=self.err,
                sleep=lambda seconds: None,
            ),
            out=self.out,
            err=self.err,
            environ={"LEARN_IELTS_SLOT": str(SLOT)},
            root=ROOT,
            run_io=self.run_io,
            http_get=self.http_get,
            http_download=self.http_download,
            encrypt=backup.gpg_encrypt if self.real_gpg else fake_encrypt,
            decrypt=backup.gpg_decrypt if self.real_gpg else fake_decrypt,
            now=lambda: FIXED_NOW,
            token=lambda: "abcd",
            disk_usage=lambda path: PLENTY,
            device_of=lambda path: 1 if self.same_device or Path(path) != self.dest else 2,
            tmp_root=self.tmp_root,
        )

    def run(self, *argv, key=True):
        args = list(argv)
        if key and "--key-file" not in args:
            args += ["--key-file", str(self.key)]
        if argv[0] == "backup" and "verify" not in argv and "--dest" not in args:
            args += ["--dest", str(self.dest)]
        code = backup.main(args, self.deps())
        return code, self.out.getvalue(), self.err.getvalue()

    def archives(self):
        return sorted(self.dest.glob("*.tar.gpg"))

    def reset_output(self):
        self.out.seek(0)
        self.out.truncate()
        self.err.seek(0)
        self.err.truncate()


class DestinationAndKeyTest(unittest.TestCase):
    def test_t1_68_backup_refuses_missing_destination(self):
        w = FakeWorld(self)
        missing = w.dest / "not-mounted" / "x"
        code, _, err = w.run("backup", "--dest", str(missing))
        self.assertEqual(code, 1)
        self.assertIn(str(missing), err)
        self.assertIn("nothing was backed up", err)
        self.assertIn("is the drive connected", err)
        self.assertFalse(missing.exists())
        self.assertFalse(any("pg_dump" in c for c in w.calls))

    def test_t1_68_backup_refuses_same_drive_without_flag(self):
        w = FakeWorld(self)
        w.same_device = True
        code, _, err = w.run("backup")
        self.assertEqual(code, 1)
        self.assertIn("same drive", err)
        self.assertEqual(w.archives(), [])
        w.reset_output()
        code, out, _ = w.run("backup", "--allow-same-drive")
        self.assertEqual(code, 0)
        self.assertIn("same drive", out)
        self.assertEqual(len(w.archives()), 1)

    def test_t1_68_backup_refuses_bad_key_files(self):
        w = FakeWorld(self)
        short = w.keydir / "short"
        short.write_bytes(b"x" * 10)
        short.chmod(0o600)
        loose = w.keydir / "loose"
        loose.write_bytes(b"x" * 40)
        loose.chmod(0o644)
        folder = w.keydir / "folder"
        folder.mkdir()
        for name, path in {"missing": w.keydir / "nope", "short": short, "loose": loose, "directory": folder}.items():
            with self.subTest(name):
                w.reset_output()
                code, _, err = w.run("backup", "--key-file", str(path))
                self.assertEqual(code, 1)
                self.assertIn("key file", err.lower())
                self.assertEqual(w.archives(), [])
                self.assertEqual(w.dumped, 0)

    def test_t1_68_backup_refuses_slot_out_of_range(self):
        w = FakeWorld(self)
        code, _, err = w.run("backup", "--slot", "10")
        self.assertEqual(code, 2)
        self.assertIn("0 to 9", err)


class KeygenTest(unittest.TestCase):
    def test_t1_68_keygen_creates_0600_and_never_overwrites(self):
        w = FakeWorld(self)
        path = w.keydir / "sub" / "new.key"
        code, out, _ = w.run("backup-keygen", "--key-file", str(path))
        self.assertEqual(code, 0)
        self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)
        content = path.read_bytes()
        self.assertGreaterEqual(len(content), 32)
        self.assertNotIn(content.decode().strip(), out)
        self.assertIn("two places", out)
        w.reset_output()
        code, _, err = w.run("backup-keygen", "--key-file", str(path))
        self.assertEqual(code, 1)
        self.assertEqual(path.read_bytes(), content)
        self.assertIn("already exists", err)

    def test_schedule_hint_prints_timer_and_cron(self):
        w = FakeWorld(self)
        code, out, _ = w.run("backup-schedule-hint", key=False)
        self.assertEqual(code, 0)
        self.assertIn("OnCalendar", out)
        self.assertIn("crontab", out)
        self.assertIn("LEARN_IELTS_BACKUP_DIR", out)


class WriteSafetyTest(unittest.TestCase):
    def test_t1_68_backup_never_overwrites(self):
        w = FakeWorld(self)
        (w.dest / "keep-me.txt").write_bytes(b"precious")
        (w.dest / "learn-ielts-s9-20261126T083000Z.tar.gpg").write_bytes(b"older backup")
        before = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in w.dest.iterdir()}
        code, _, err = w.run("backup")
        self.assertEqual(code, 1)
        self.assertIn("already exists", err)
        after = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in w.dest.iterdir()}
        self.assertEqual(before, after)
        self.assertEqual(list(w.tmp_root.iterdir()), [])

    def test_final_name_created_after_the_early_check_is_not_overwritten(self):
        w = FakeWorld(self)
        work = Path(tempfile.mkdtemp(prefix="bk-test-work-"))
        self.addCleanup(shutil.rmtree, work, True)
        tar_path = work / "archive.tar"
        with tarfile.open(tar_path, "w") as tar:
            data = b'{"dump": {"path": "postgres/x.dump", "sha256": "0"}, "files": []}'
            info = tarfile.TarInfo("manifest.json")
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
        final = w.dest / "same-name.tar.gpg"
        final.write_bytes(b"other backup")
        with mock.patch.object(backup, "open_archive"):
            with self.assertRaises(backup.Failure) as raised:
                backup.write_encrypted(w.deps(), tar_path, w.dest, final.name, w.key, work)
        self.assertIn("already exists", str(raised.exception))
        self.assertEqual(final.read_bytes(), b"other backup")
        self.assertEqual([p.name for p in w.dest.iterdir()], [final.name])

    def test_drive_without_hard_links_still_gets_the_archive(self):
        w = FakeWorld(self)
        with mock.patch.object(backup.os, "link", side_effect=PermissionError(1, "Operation not permitted")):
            code, out, err = w.run("backup")
        self.assertEqual(code, 0, err)
        self.assertEqual([p.name for p in w.dest.iterdir()], ["learn-ielts-s9-20261126T083000Z.tar.gpg"])
        self.assertEqual(stat.S_IMODE(w.archives()[0].stat().st_mode), 0o600)
        self.assertEqual(list(w.tmp_root.iterdir()), [])

    def test_drive_without_hard_links_never_overwrites(self):
        w = FakeWorld(self)
        work = Path(tempfile.mkdtemp(prefix="bk-test-work-"))
        self.addCleanup(shutil.rmtree, work, True)
        tar_path = work / "archive.tar"
        tar_path.write_bytes(b"plain")
        final = w.dest / "same-name.tar.gpg"
        final.write_bytes(b"other backup")
        no_links = mock.patch.object(backup.os, "link", side_effect=PermissionError(1, "no"))
        with mock.patch.object(backup, "open_archive"), no_links:
            with self.assertRaises(backup.Failure) as raised:
                backup.write_encrypted(w.deps(), tar_path, w.dest, final.name, w.key, work)
        self.assertIn("Nothing was overwritten", str(raised.exception))
        self.assertEqual(final.read_bytes(), b"other backup")
        self.assertEqual([p.name for p in w.dest.iterdir()], [final.name])

    def test_failed_copy_on_a_drive_without_links_removes_only_its_own_file(self):
        w = FakeWorld(self)
        bystander = w.dest / "bystander.txt"
        bystander.write_bytes(b"not mine")
        with (
            mock.patch.object(backup.os, "link", side_effect=PermissionError(1, "no")),
            mock.patch.object(backup.shutil, "copyfileobj", side_effect=OSError(28, "No space left on device")),
        ):
            code, _, err = w.run("backup")
        self.assertEqual(code, 1)
        self.assertIn("File error", err)
        self.assertEqual([p.name for p in w.dest.iterdir()], ["bystander.txt"])
        self.assertEqual(list(w.tmp_root.iterdir()), [])

    def test_disk_full_while_dumping_is_a_message_not_a_traceback(self):
        w = FakeWorld(self)
        with mock.patch.object(backup, "dump_database", side_effect=OSError(28, "No space left on device", "/tmp/x/db.dump")):
            code, _, err = w.run("backup")
        self.assertEqual(code, 1)
        self.assertIn("File error: No space left on device (/tmp/x/db.dump). Nothing was backed up.", err)
        self.assertNotIn("Traceback", err)
        self.assertEqual(list(w.tmp_root.iterdir()), [])
        self.assertEqual(list(w.dest.iterdir()), [])

    def test_database_tool_errors_hide_row_text(self):
        secret = "secret essay text"
        stderr = (
            "pg_restore: error: COPY failed for table \"users\": ERROR:  duplicate key\n"
            f"CONTEXT:  COPY users, line 1: \"{secret}\"\n"
            f"DETAIL:  Key (email)=({secret}) already exists.\n"
            f"pg_restore: error: line 2: \"{secret}\"\n"
        )
        self.assertNotIn(secret, backup.safe_error(stderr))
        self.assertIn("duplicate key", backup.safe_error(stderr))
        self.assertEqual(backup.safe_error(f"CONTEXT: x\n{secret}"), "no details available")
        w = FakeWorld(self)
        archive = RestoreTest.make_archive(self, w)
        original = w.run_io

        def failing(cmd, timeout, env=None, stdin=None, stdout=None):
            done = original(cmd, timeout, env, stdin, stdout)
            if "pg_restore" in cmd:
                done.returncode, done.stderr = 1, stderr
            return done

        w.run_io = failing
        code, out, err = w.run("restore", str(archive))
        self.assertEqual(code, 1)
        self.assertIn("duplicate key", err)
        self.assertNotIn(secret, out + err)

    def test_t1_68_backup_removes_work_area_on_failure(self):
        w = FakeWorld(self)
        w.fail_dump = True
        code, _, err = w.run("backup")
        self.assertEqual(code, 1)
        self.assertIn("pg_dump", err)
        self.assertEqual(list(w.tmp_root.iterdir()), [])
        self.assertEqual(list(w.dest.iterdir()), [])

    def test_failure_after_partial_created_removes_only_the_partial(self):
        w = FakeWorld(self)
        bystander = w.dest / "bystander.partial"
        bystander.write_bytes(b"not mine")
        deps = w.deps()

        def broken(source, target, key_file):
            target.write(b"half")
            raise backup.Failure("encryption stopped")

        deps.encrypt = broken
        code = backup.main(["backup", "--dest", str(w.dest), "--key-file", str(w.key)], deps)
        self.assertEqual(code, 1)
        self.assertEqual([p.name for p in w.dest.iterdir()], ["bystander.partial"])
        self.assertEqual(bystander.read_bytes(), b"not mine")
        self.assertEqual(list(w.tmp_root.iterdir()), [])

    def test_backup_success_writes_one_0600_archive_and_reports(self):
        w = FakeWorld(self)
        code, out, _ = w.run("backup")
        self.assertEqual(code, 0)
        archives = w.archives()
        self.assertEqual([a.name for a in archives], ["learn-ielts-s9-20261126T083000Z.tar.gpg"])
        self.assertEqual(stat.S_IMODE(archives[0].stat().st_mode), 0o600)
        self.assertEqual([p.name for p in w.dest.iterdir()], [archives[0].name])
        self.assertIn("8 rows", out)
        self.assertIn("1 file", out)
        self.assertEqual(list(w.tmp_root.iterdir()), [])
        self.assertNotIn(w.key.read_text().strip(), out)


class EncryptionTest(unittest.TestCase):
    @unittest.skipUnless(HAVE_GPG, "gpg is not installed")
    def test_t1_68_archive_is_encrypted(self):
        w = FakeWorld(self, real_gpg=True)
        code, _, err = w.run("backup")
        self.assertEqual(code, 0, err)
        archive = w.archives()[0]
        data = archive.read_bytes()
        self.assertNotIn(b"MARKER-DUMP", data)
        self.assertNotIn(b"manifest.json", data)
        self.assertFalse(tarfile.is_tarfile(archive))

    @unittest.skipUnless(HAVE_GPG, "gpg is not installed")
    def test_gpg_wrong_key_and_flipped_byte_fail(self):
        w = FakeWorld(self, real_gpg=True)
        self.assertEqual(w.run("backup")[0], 0)
        archive = w.archives()[0]
        other = w.keydir / "other"
        backup.write_new_key(other)
        flipped = w.keydir / "flipped.tar.gpg"
        raw = bytearray(archive.read_bytes())
        raw[len(raw) // 2] ^= 0xFF
        flipped.write_bytes(bytes(raw))
        cases = {
            "wrong key": ["restore", str(archive), "--key-file", str(other)],
            "flipped byte": ["restore", str(flipped)],
        }
        for name, args in cases.items():
            with self.subTest(name):
                w.reset_output()
                w.sql.clear()
                code, _, err = w.run(*args)
                self.assertEqual(code, 1)
                self.assertIn("cannot decrypt", err)
                self.assertEqual(w.sql, [])

    def test_t1_68_wrong_key_or_flipped_byte_fails_before_restore(self):
        w = FakeWorld(self)
        self.assertEqual(w.run("backup")[0], 0)
        archive = w.archives()[0]
        other = w.keydir / "other"
        backup.write_new_key(other)
        flipped = w.keydir / "flipped.tar.gpg"
        raw = bytearray(archive.read_bytes())
        raw[100] ^= 0xFF
        flipped.write_bytes(bytes(raw))
        cut = w.keydir / "short.tar.gpg"
        cut.write_bytes(archive.read_bytes()[:50])
        cases = {
            "wrong key": ["restore", str(archive), "--key-file", str(other)],
            "flipped byte": ["restore", str(flipped)],
            "truncated": ["restore", str(cut)],
        }
        for name, args in cases.items():
            with self.subTest(name):
                w.reset_output()
                w.calls.clear()
                w.sql.clear()
                code, _, err = w.run(*args)
                self.assertEqual(code, 1)
                self.assertIn("cannot decrypt", err)
                self.assertEqual(w.sql, [])
                self.assertFalse(any("pg_restore" in c for c in w.calls))


class ManifestTest(unittest.TestCase):
    def test_t1_68_manifest_rejects_path_escape(self):
        for key in ("../../x", "/etc/x", "a/../../x", "", "a\0b", "a/./b/../../../c"):
            with self.subTest(key=key):
                with self.assertRaises(backup.Failure):
                    backup.safe_member_path("files/b", key)
        self.assertEqual(backup.safe_member_path("files/b", "dir/ü file.txt"), "files/b/dir/ü file.txt")

    def test_backup_with_escaping_object_key_writes_nothing(self):
        w = FakeWorld(self, objects={"../../evil": b"x"})
        code, _, err = w.run("backup")
        self.assertEqual(code, 1)
        self.assertIn("outside", err)
        self.assertEqual(list(w.dest.iterdir()), [])
        self.assertEqual(list(w.tmp_root.iterdir()), [])

    def test_extraction_refuses_member_outside_layout(self):
        work = Path(tempfile.mkdtemp(prefix="bk-extract-"))
        self.addCleanup(shutil.rmtree, work, True)
        tar_path = work / "bad.tar"
        with tarfile.open(tar_path, "w") as tar:
            info = tarfile.TarInfo("../../escape")
            info.size = 1
            tar.addfile(info, io.BytesIO(b"x"))
        with self.assertRaises(backup.Failure):
            backup.extract_archive(tar_path, work / "out")
        self.assertFalse((work.parent / "escape").exists())

    def test_t1_68_compare_counts_reports_mismatch(self):
        self.assertEqual(backup.compare_counts({"a.t": 3}, {"a.t": 3}), [])
        cases = [
            ("a.t", {"a.t": 3}, {"a.t": 2}),
            ("a.u", {"a.t": 3, "a.u": 1}, {"a.t": 3}),
            ("a.v", {"a.t": 3}, {"a.t": 3, "a.v": 0}),
        ]
        for table, manifest, restored in cases:
            with self.subTest(table):
                problems = backup.compare_counts(manifest, restored)
                self.assertEqual(len(problems), 1)
                self.assertIn(table, problems[0])


class RestoreTest(unittest.TestCase):
    def make_archive(self, w):
        self.assertEqual(w.run("backup")[0], 0)
        w.reset_output()
        return w.archives()[0]

    def test_t1_68_restore_refuses_live_database_and_non_empty_files_dir(self):
        w = FakeWorld(self)
        archive = self.make_archive(w)
        w.calls.clear()
        code, _, err = w.run("restore", str(archive), "--db", "learn_ielts_s9")
        self.assertEqual(code, 1)
        self.assertIn("live database", err)
        w.reset_output()
        full = w.keydir / "full"
        full.mkdir()
        (full / "x").write_bytes(b"1")
        code, _, err = w.run("restore", str(archive), "--files-to", str(full))
        self.assertEqual(code, 1)
        self.assertIn("not empty", err)
        self.assertEqual([p.name for p in full.iterdir()], ["x"])
        self.assertEqual(w.sql, [s for s in w.sql if "query_to_xml" in s])
        self.assertFalse(any("pg_restore" in c for c in w.calls))

    def test_restore_creates_temp_database_and_reports_match(self):
        w = FakeWorld(self)
        archive = self.make_archive(w)
        target = w.keydir / "files"
        code, out, err = w.run("restore", str(archive), "--files-to", str(target))
        self.assertEqual(code, 0, err)
        self.assertIn("MATCH", out)
        self.assertIn(TEMP_DB, out)
        self.assertIn("by hand", out)
        self.assertEqual(w.restored[TEMP_DB], DUMP)
        self.assertEqual((target / "files" / "learn-ielts-s9-uploads" / "a b" / "ü.txt").read_bytes(), b"hello")
        self.assertFalse([s for s in w.sql if "DROP" in s])

    def test_restore_reports_mismatch_and_exits_1(self):
        w = FakeWorld(self)
        archive = self.make_archive(w)
        w.counts = {"public.t": 2, "other.u": 5}
        code, out, _ = w.run("restore", str(archive))
        self.assertEqual(code, 1)
        self.assertIn("MISMATCH", out)
        self.assertIn("public.t", out)

    def test_t1_68_verify_drops_only_its_own_database(self):
        w = FakeWorld(self)
        archive = self.make_archive(w)
        w.sql.clear()
        code, out, _ = w.run("backup", "verify", str(archive))
        self.assertEqual(code, 0)
        drops = [s for s in w.sql if "DROP" in s]
        self.assertEqual(drops, [f'DROP DATABASE "{TEMP_DB}"'])
        self.assertIn("MATCH", out)

    def test_drop_refuses_names_outside_the_pattern(self):
        w = FakeWorld(self)
        for name in ("learn_ielts_s9", "restore_x", f"{TEMP_DB}; select 1", "postgres"):
            with self.subTest(name):
                with self.assertRaises(backup.Failure):
                    backup.drop_temporary_database(w.deps(), SLOT, name)
        self.assertEqual(w.sql, [])


KEY_TABLES = {
    "content.tests": 3,
    "content.sections": 4,
    "content.files": 2,
    "practice.attempts": 1,
    "practice.attempt_grades": 1,
    "learning.error_instances": 35,
    "learning.error_patterns": 6,
    "learning.graded_events": 1,
}
LIVE_DB = slot.names(SLOT)["database"]


class KeyFiguresTest(unittest.TestCase):
    def world(self):
        w = FakeWorld(self)
        w.counts = dict(KEY_TABLES)
        self.assertEqual(w.run("backup")[0], 0)
        w.reset_output()
        return w, w.archives()[0]

    def test_t2_38_verify_prints_key_figures_for_archive_restored_and_live(self):
        w, archive = self.world()
        code, out, _ = w.run("backup", "verify", str(archive))
        self.assertEqual(code, 0)
        self.assertIn("Key figures", out)
        self.assertIn("content.tests: archive 3, restored 3, live 3", out)
        self.assertIn("files: archive 1, restored 1, live 1", out)
        self.assertLess(out.index("Tables compared"), out.index("Key figures"))
        self.assertLess(out.index("Key figures"), out.index("MATCH"))

    def test_t2_38_key_figures_error_entries_mismatch_fails(self):
        w, archive = self.world()
        w.counts_by_database[TEMP_DB] = {**KEY_TABLES, "learning.error_instances": 34}
        code, out, _ = w.run("backup", "verify", str(archive))
        self.assertEqual(code, 1)
        self.assertIn("MISMATCH", out)
        self.assertIn("learning.error_instances: archive 35, restored 34, live 35", out)

    def test_t2_38_live_change_after_backup_is_a_note_not_a_failure(self):
        w, archive = self.world()
        w.counts_by_database[LIVE_DB] = {**KEY_TABLES, "content.tests": 5}
        code, out, _ = w.run("backup", "verify", str(archive))
        self.assertEqual(code, 0)
        self.assertIn("MATCH", out)
        self.assertNotIn("MISMATCH", out)
        self.assertIn("content.tests: archive 3, restored 3, live 5 (live has changed since the backup)", out)
        self.assertEqual(out.count("live has changed"), 1)

    def test_t2_38_missing_table_prints_dash(self):
        w = FakeWorld(self)
        w.counts = {k: v for k, v in KEY_TABLES.items() if k != "learning.error_patterns"}
        self.assertEqual(w.run("backup")[0], 0)
        w.reset_output()
        code, out, _ = w.run("backup", "verify", str(w.archives()[0]))
        self.assertEqual(code, 0)
        self.assertIn("learning.error_patterns: archive -, restored -, live -", out)

    def test_t2_38_live_count_failure_does_not_hide_the_restore(self):
        w, archive = self.world()
        w.live_count_fails = True
        code, out, err = w.run("backup", "verify", str(archive))
        self.assertEqual(code, 0, err)
        self.assertIn("content.tests: archive 3, restored 3, live -", out)
        self.assertIn("MATCH", out)

    def test_t2_38_key_figures_print_numbers_only(self):
        w, archive = self.world()
        marker = "SECRET-ROW-MARKER"
        w.live_count_fails = True
        w.live_error_text = f"psql: error: boom\nDETAIL: Key (note)=({marker}) exists."
        code, out, err = w.run("backup", "verify", str(archive))
        self.assertEqual(code, 0)
        self.assertNotIn(marker, out + err)
        for line in out.splitlines():
            if ": archive " in line:
                self.assertRegex(line, r"^\s*[a-z_.]+: archive [-\d]+, restored [-\d]+, live [-\d]+( \(.*\))?$")

    def test_t2_38_restore_prints_same_block_and_keeps_database(self):
        w, archive = self.world()
        code, out, _ = w.run("restore", str(archive))
        self.assertEqual(code, 0)
        self.assertIn("content.tests: archive 3, restored 3, live 3", out)
        self.assertIn("learning.error_instances: archive 35, restored 35, live 35", out)
        self.assertIn(f"The temporary database {TEMP_DB} stays", out)


@contextlib.contextmanager
def docker_lock():
    with open(LOCK_FILE, "w") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(handle, fcntl.LOCK_UN)


def other_containers():
    done = subprocess.run(
        ["docker", "ps", "--format", "{{.Names}}"], capture_output=True, text=True, timeout=30, check=True
    )
    return sorted(n for n in done.stdout.split() if not n.startswith(f"learn-ielts-s{SLOT}"))


class RealStackTest(unittest.TestCase):
    """Slot 9 only, never the owner's slots. A failing container is a failure, not a skip."""

    @classmethod
    def setUpClass(cls):
        lock = docker_lock()
        lock.__enter__()
        cls.addClassCleanup(lock.__exit__, None, None, None)
        deps = slot.Deps(out=io.StringIO(), err=io.StringIO())
        if slot.main(["up", str(SLOT)], deps) != 0:
            raise AssertionError(deps.err.getvalue())
        cls.addClassCleanup(slot.main, ["down", str(SLOT)], slot.Deps(out=io.StringIO(), err=io.StringIO()))
        cls.suffix = uuid.uuid4().hex[:8]
        cls.names = slot.names(SLOT)
        cls.s3 = slot.service_env(SLOT)["S3_ENDPOINT"]

    def psql(self, sql, database=None):
        done = slot.run_compose(
            SLOT,
            ["exec", "-T", "postgres", "psql", "-U", slot.DB_USER, "-d", database or self.names["database"], "-tA", "-c", sql],
            slot.Deps(),
            timeout=60,
        )
        if done.returncode != 0:
            raise AssertionError(done.stderr)
        return done.stdout.strip()

    def put(self, key, data):
        url = f"{self.s3}/{self.names['bucket']}/{urllib.parse.quote(key)}"
        with urllib.request.urlopen(urllib.request.Request(url, data=data, method="PUT"), timeout=HTTP_TIMEOUT):
            pass
        self.addCleanup(self.delete, key)

    def delete(self, key):
        url = f"{self.s3}/{self.names['bucket']}/{urllib.parse.quote(key)}"
        with contextlib.suppress(OSError):
            with urllib.request.urlopen(urllib.request.Request(url, method="DELETE"), timeout=HTTP_TIMEOUT):
                pass

    def seed_database(self):
        a, b = f"bk_a_{self.suffix}", f"bk_b_{self.suffix}"
        for schema in (a, b):
            self.psql(f"CREATE SCHEMA {schema}")
            self.addCleanup(self.psql, f"DROP SCHEMA {schema} CASCADE")
        self.psql(f"CREATE TABLE {a}.items (id int, note text)")
        self.psql(f"INSERT INTO {a}.items SELECT g, 'n' || g FROM generate_series(1, 7) g")
        self.psql(f"CREATE TABLE {b}.empty_one (id int)")
        self.psql(f"CREATE TABLE {b}.more (id int)")
        self.psql(f"INSERT INTO {b}.more SELECT generate_series(1, 3)")
        return {f"{a}.items": 7, f"{b}.empty_one": 0, f"{b}.more": 3}

    def run_cli(self, *argv):
        out, err = io.StringIO(), io.StringIO()
        deps = learn.Deps(out=out, err=err, environ={**os.environ, "LEARN_IELTS_SLOT": str(SLOT)})
        code = learn.main(list(argv), deps)
        return code, out.getvalue(), err.getvalue()

    def temp_folder(self):
        tmp = Path(tempfile.mkdtemp(prefix="bk-real-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        return tmp

    def real_deps(self):
        return backup.BackupDeps(slot=slot.Deps(), environ=dict(os.environ), root=ROOT)

    def test_t1_68_backup_then_restore_counts_match(self):
        expected = self.seed_database()
        objects = {
            f"plain-{self.suffix}.txt": b"plain",
            f"dir {self.suffix}/tên tệp ü.txt": "xin chào".encode(),
            f"deep/{self.suffix}/x.bin": os.urandom(2048),
        }
        for key, data in objects.items():
            self.put(key, data)
        tmp = self.temp_folder()
        key, dest, files = tmp / "key", tmp / "out", tmp / "files"
        dest.mkdir()
        before = other_containers()
        self.assertEqual(self.run_cli("backup-keygen", "--key-file", str(key))[0], 0)
        code, _, err = self.run_cli("backup", "--dest", str(dest), "--key-file", str(key), "--allow-same-drive")
        self.assertEqual(code, 0, err)
        archives = list(dest.glob("learn-ielts-s9-*.tar.gpg"))
        self.assertEqual(len(archives), 1)
        self.assertNotIn(b"PGDMP", archives[0].read_bytes())
        code, out, err = self.run_cli("restore", str(archives[0]), "--key-file", str(key), "--files-to", str(files))
        self.assertEqual(code, 0, err)
        self.assertIn("MATCH", out)
        name = re.search(r"restore_\d{8}T\d{6}_[0-9a-f]{4}", out).group(0)
        self.addCleanup(backup.drop_temporary_database, self.real_deps(), SLOT, name)
        restored = backup.table_counts(self.real_deps(), SLOT, name)
        for table, count in expected.items():
            self.assertEqual(restored[table], count)
        for okey, data in objects.items():
            path = files / "files" / self.names["bucket"] / okey
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), hashlib.sha256(data).hexdigest())
        self.assertEqual(other_containers(), before)

    def test_t1_68_live_database_untouched_by_restore(self):
        self.seed_database()
        tmp = self.temp_folder()
        key, dest = tmp / "key", tmp / "out"
        dest.mkdir()
        self.run_cli("backup-keygen", "--key-file", str(key))
        live_before = backup.table_counts(self.real_deps(), SLOT, self.names["database"])
        containers = other_containers()
        code, _, err = self.run_cli("backup", "--dest", str(dest), "--key-file", str(key), "--allow-same-drive")
        self.assertEqual(code, 0, err)
        archive = next(dest.glob("*.tar.gpg"))
        code, out, err = self.run_cli("backup", "verify", str(archive), "--key-file", str(key))
        self.assertEqual(code, 0, err)
        self.assertIn("MATCH", out)
        self.assertEqual(backup.table_counts(self.real_deps(), SLOT, self.names["database"]), live_before)
        self.assertEqual(other_containers(), containers)


if __name__ == "__main__":
    unittest.main()
