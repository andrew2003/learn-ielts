import subprocess
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import gitrepo  # noqa: E402
from gitrepo import commit_all, git, make_repo, run_guard, write  # noqa: E402

MIB = 1024 * 1024
MIGRATION = "services/identity/migrations/20260101000000_a.sql"


def repo_with(test, files):
    folder = make_repo(test)
    for name, content in files.items():
        write(folder, name, content)
    commit_all(folder)
    return folder


class FilesRuleTest(unittest.TestCase):
    def test_f01_r19_guard_rejects_book_and_audio_by_extension(self):
        folder = repo_with(self, {"x.mp3": "a", "book.PDF": "b", "a.epub": "c", "ok.txt": "fine"})
        code, out = run_guard(folder, "files")
        self.assertEqual(code, 1)
        for name in ("x.mp3", "book.PDF", "a.epub"):
            self.assertIn(name, out)
        self.assertNotIn("ok.txt", out)

    def test_f01_r19_guard_rejects_book_renamed_to_txt(self):
        files = {
            "notes.txt": b"%PDF-" + b"1.7 text",
            "a.dat": b"ID3\x03\x00\x00",
            "b.dat": b"RIFF\x00\x00\x00\x00WAVEfmt ",
            "c.dat": b"OggS\x00\x02",
            "d.dat": b"fLaC\x00\x00",
            "e.dat": b"\x00\x00\x00\x18ftypisom",
            "f.dat": b"\xff\xfb\x90\x00",
            "g.dat": b"\xff\xf3\x90\x00",
            "h.dat": b"\xff\xf2\x90\x00",
            "plain.dat": b"RIFF-not-a-wave file",
        }
        code, out = run_guard(repo_with(self, files), "files")
        self.assertEqual(code, 1)
        for name in files:
            if name != "plain.dat":
                self.assertIn(name, out)
        self.assertNotIn("plain.dat", out)

    def test_f01_r19_guard_rejects_key_like_strings_without_printing_them(self):
        secrets = [
            "sk-ant-" + "a" * 30,
            "ghp_" + "B" * 36,
            "AKIA" + "Q" * 16,
            "-----BEGIN " + "RSA PRIVATE KEY-----",
        ]
        text = "line one\n" + "\n".join(f"value = '{item}'" for item in secrets) + "\n"
        code, out = run_guard(repo_with(self, {"src/config.ts": text}), "files")
        self.assertEqual(code, 1)
        self.assertIn("src/config.ts:2", out)
        self.assertIn("src/config.ts:5", out)
        for item in secrets:
            self.assertNotIn(item, out)
            self.assertNotIn(item[6:20], out)

    def test_f01_r19_guard_accepts_clean_repo(self):
        files = {"src/a.ts": "export const a = 1;\n", ".env.example": "API_KEY=\nOTHER=\n", "README.md": "Hello\n"}
        code, out = run_guard(repo_with(self, files), "files")
        self.assertEqual((code, out), (0, ""))

    def test_f01_r19_guard_rejects_env_and_key_files(self):
        names = [".env", ".env.local", "a.pem", "id_rsa", "deep/secrets.env", "x.p12"]
        folder = repo_with(self, {**{name: "v" for name in names}, ".env.example": "A=\n"})
        code, out = run_guard(folder, "files")
        self.assertEqual(code, 1)
        for name in names:
            self.assertIn(name, out)
        self.assertNotIn(".env.example", out)

    def test_f01_r19_guard_rejects_local_only_paths_and_big_files(self):
        big = "a" * (3 * MIB)
        files = {
            "docs/x.md": "d",
            "CLAUDE" + ".md": "c",
            "work/a.md": "w",
            "src/big.txt": big,
            "pnpm-lock.yaml": big,
            "src/small.txt": "ok",
        }
        code, out = run_guard(repo_with(self, files), "files")
        self.assertEqual(code, 1)
        for name in ("docs/x.md", "CLAUDE" + ".md", "work/a.md", "src/big.txt"):
            self.assertIn(name, out)
        self.assertNotIn("pnpm-lock.yaml", out)
        self.assertNotIn("src/small.txt", out)

    def test_t1_07_guard_trace_words(self):
        code_word = "Q" + "Đ" + "-12"
        path_word = "work" + "/tasks"
        files = {
            "src/a.ts": f"// see {code_word}\n",
            "src/b.ts": f"// brief at {path_word}/T-1.md\n",
            "src/c.ts": "// the app calls Claude through the AI service\n",
        }
        code, out = run_guard(repo_with(self, files), "files")
        self.assertEqual(code, 1)
        self.assertIn("src/a.ts:1", out)
        self.assertIn("src/b.ts:1", out)
        self.assertNotIn("src/c.ts", out)
        self.assertNotIn(code_word, out)


class LanguageRuleTest(unittest.TestCase):
    def test_t1_07_language_rule(self):
        vietnamese = "const s = 'Xin chào, Việt Nam đẹp';\n"
        files = {
            "src/a.ts": "ok\n" + vietnamese,
            "src/b.ts": "const cafe = 'café';\n",
            "docs/a.md": vietnamese,
            "apps/web/src/locales/vi.json": vietnamese,
            ".github/x.md": vietnamese,
            "scripts/y.py": vietnamese,
            "tests/fixtures/z.json": vietnamese,
            "content/g.md": vietnamese,
        }
        code, out = run_guard(repo_with(self, files), "language")
        self.assertEqual(code, 1)
        self.assertEqual(out.strip(), "language src/a.ts:2 Vietnamese text outside the allowed places")

    def test_language_rule_accepts_accents_that_are_not_vietnamese(self):
        folder = repo_with(self, {"src/b.ts": "naïve façade über señor\n"})
        self.assertEqual(run_guard(folder, "language")[0], 0)

    def test_language_rule_skips_binary_files(self):
        folder = repo_with(self, {"src/img.bin": b"\x00\x01 \xe1\xbb\x87"})
        self.assertEqual(run_guard(folder, "language")[0], 0)


class MigrationsRuleTest(unittest.TestCase):
    def base(self):
        folder = repo_with(self, {MIGRATION: "select 1;\n"})
        git(folder, "branch", "base")
        git(folder, "checkout", "-q", "-b", "work")
        return folder

    def test_t1_07_migrations_immutable(self):
        folder = self.base()
        write(folder, MIGRATION, "select 2;\n")
        commit_all(folder)
        code, out = run_guard(folder, "migrations", "--base", "base")
        self.assertEqual(code, 1)
        self.assertIn(MIGRATION, out)

        folder = self.base()
        git(folder, "rm", "-q", MIGRATION)
        commit_all(folder)
        code, out = run_guard(folder, "migrations", "--base", "base")
        self.assertEqual(code, 1)
        self.assertIn(MIGRATION, out)

        folder = self.base()
        git(folder, "mv", MIGRATION, "services/identity/migrations/20260101000000_renamed.sql")
        commit_all(folder)
        code, out = run_guard(folder, "migrations", "--base", "base")
        self.assertEqual(code, 1)
        self.assertIn(MIGRATION, out)

        folder = self.base()
        write(folder, "services/identity/migrations/20260102000000_b.sql", "select 3;\n")
        commit_all(folder)
        self.assertEqual(run_guard(folder, "migrations", "--base", "base")[0], 0)

    def test_t1_07_migrations_same_version_twice_fails_and_missing_base_exits_two(self):
        folder = self.base()
        write(folder, "services/identity/migrations/20260103000000_c.sql", "select 3;\n")
        write(folder, "services/identity/migrations/20260103000000_d.sql", "select 4;\n")
        commit_all(folder)
        code, out = run_guard(folder, "migrations", "--base", "base")
        self.assertEqual(code, 1)
        self.assertIn("20260103000000", out)
        code, out = run_guard(folder, "migrations", "--base", "no-such-ref")
        self.assertEqual(code, 2)
        self.assertIn("no-such-ref", out)

    def test_migrations_outside_services_are_not_checked(self):
        folder = repo_with(self, {"crates/common/migrations/20260101000000_a.sql": "x\n"})
        git(folder, "branch", "base")
        write(folder, "crates/common/migrations/20260101000000_a.sql", "y\n")
        commit_all(folder)
        self.assertEqual(run_guard(folder, "migrations", "--base", "base")[0], 0)

    def test_usage_errors_exit_two(self):
        folder = repo_with(self, {"a.txt": "a"})
        self.assertEqual(run_guard(folder)[0], 2)
        self.assertEqual(run_guard(folder, "bogus")[0], 2)
        self.assertEqual(run_guard(folder, "migrations")[0], 2)


class AllRuleTest(unittest.TestCase):
    def test_t1_07_all_combines_findings(self):
        files = {"a.mp3": "x", "src/k.ts": "k = '" + "sk-ant-" + "z" * 30 + "'\n", "src/v.ts": "// đẹp\n"}
        code, out = run_guard(repo_with(self, files), "all")
        self.assertEqual(code, 1)
        rules = {line.split()[0] for line in out.strip().splitlines()}
        self.assertEqual(rules, {"extension", "secret", "language"})

    def test_all_with_base_includes_migrations(self):
        folder = repo_with(self, {"services/a/migrations/20260101000000_a.sql": "x\n"})
        git(folder, "branch", "base")
        write(folder, "services/a/migrations/20260101000000_a.sql", "y\n")
        commit_all(folder)
        self.assertEqual(run_guard(folder, "all")[0], 0)
        self.assertEqual(run_guard(folder, "all", "--base", "base")[0], 1)


class RealRepositoryTest(unittest.TestCase):
    def test_t1_07_real_repository_is_clean(self):
        before = git(gitrepo.ROOT, "status", "--porcelain", "-uall").stdout
        for command in ("files", "language"):
            result = subprocess.run(
                [sys.executable, str(gitrepo.GUARD), command], cwd=gitrepo.ROOT, capture_output=True, text=True, check=False
            )
            self.assertEqual((result.returncode, result.stdout), (0, ""), command)
        self.assertEqual(git(gitrepo.ROOT, "status", "--porcelain", "-uall").stdout, before)


if __name__ == "__main__":
    unittest.main()
