import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"
JOBS = ["guard", "rust", "web", "scripts", "e2e", "ci"]
NOT_REQUIRED_YET = ["e2e"]
ALLOWED_ACTIONS = {"actions/checkout", "actions/setup-node", "pnpm/action-setup", "Swatinem/rust-cache"}


def text():
    return WORKFLOW.read_text()


def job_blocks():
    body = text().split("\njobs:\n", 1)[1]
    parts = re.split(r"^  ([a-z0-9]+):\n", body, flags=re.MULTILINE)
    return {parts[i]: parts[i + 1] for i in range(1, len(parts), 2)}


class WorkflowStructureTest(unittest.TestCase):
    def test_t1_07_workflow_structure(self):
        content = text()
        blocks = job_blocks()
        self.assertEqual(sorted(blocks), sorted(JOBS))
        uses = re.findall(r"^\s*-?\s*uses:\s*(\S+)(.*)$", content, flags=re.MULTILINE)
        self.assertGreaterEqual(len(uses), 4)
        for reference, comment in uses:
            self.assertRegex(reference, r"^[\w.-]+/[\w.-]+@[0-9a-f]{40}$")
            self.assertIn(reference.split("@")[0], ALLOWED_ACTIONS)
            self.assertRegex(comment, r"#\s*v\d")
        self.assertNotIn("pull_request_target", content)
        self.assertNotIn("secrets.", content)
        self.assertRegex(content, r"(?m)^permissions:\n  contents: read\n")
        self.assertEqual(len(re.findall(r"^    timeout-minutes: \d+$", content, flags=re.MULTILINE)), len(JOBS))
        for name, block in blocks.items():
            self.assertRegex(block, r"(?m)^    timeout-minutes: \d+$", name)
        final = blocks["ci"]
        self.assertIn("if: always()", final)
        needs = re.search(r"needs:.*", final).group(0)
        for name in JOBS[:-1]:
            if name not in NOT_REQUIRED_YET:
                self.assertIn(name, needs)
        self.assertIn("pull_request:", content)
        self.assertIn("push:", content)
        self.assertLessEqual(len(re.findall(r"\bsleep\b", content)), 1)

    def test_t1_07_workflow_versions_match_repo_pins(self):
        content = text()
        mise = tomllib.loads((ROOT / "mise.toml").read_text())
        self.assertIn(f"node-version: {mise['tools']['node']}", content)
        compose = (ROOT / "infra" / "local" / "compose.yaml").read_text()
        for pattern in (r"image: (postgres:[\w.-]+)", r"image: (nats:[\w.-]+)"):
            tag = re.search(pattern, compose).group(1)
            self.assertIn(tag, content)
        for name in ("TEST_DATABASE_URL", "NATS_URL"):
            self.assertIn(name, content)
        commands = [
            "cargo fmt --check",
            "cargo clippy --workspace --all-targets -- -D warnings",
            "cargo test --workspace",
            "pnpm install --frozen-lockfile",
            "pnpm format:check",
            "pnpm lint",
            "pnpm typecheck",
            "pnpm test",
            "pnpm build",
            "python3 scripts/repo_guard.py all",
            "python3 -m unittest discover -s infra/local/tests -t . -p test_slot.py",
            "cargo run -q -p learning --bin learning-grammar -- check content/grammar",
            "python3 -m unittest discover -s content/grammar/tools/tests -t content/grammar/tools",
            "python3 content/grammar/tools/check_content.py content/grammar",
        ]
        for command in commands:
            self.assertIn(command, content)
        self.assertIn("working-directory: scripts/tests", content)
        flattened = " ".join(content.split())
        self.assertIn("python3 -m unittest test_learn", flattened)
        for module in (
            "test_web_workspace",
            "test_repo_guard",
            "test_pre_push",
            "test_ci_workflow",
            "test_toolchain.PinnedFilesTest",
            "test_backup.RestoreTest",
        ):
            self.assertIn(module, flattened)
        self.assertNotIn("test_toolchain.ShimTest", flattened)
        self.assertNotIn("test_backup.RealStackTest", flattened)
        self.assertNotIn("unittest discover -s scripts/tests", flattened)

    def test_t1_22_ci_has_an_e2e_job_that_runs_the_command_and_is_not_required_yet(self):
        blocks = job_blocks()
        block = blocks["e2e"]
        self.assertIn("python3 scripts/learn.py e2e", block)
        self.assertIn("pnpm install --frozen-lockfile", block)
        self.assertRegex(block, r"(?m)^    timeout-minutes: 40$")
        self.assertIn("ubuntu-24.04", block)
        self.assertIn("rustup toolchain install", block)
        self.assertIn(f"node-version: {tomllib.loads((ROOT / 'mise.toml').read_text())['tools']['node']}", block)
        needs = re.search(r"needs:.*", blocks["ci"]).group(0)
        self.assertNotIn("e2e", needs)
        uses = re.findall(r"^\s*-?\s*uses:\s*(\S+)", block, flags=re.MULTILINE)
        self.assertGreaterEqual(len(uses), 4)
        for reference in uses:
            self.assertRegex(reference, r"^[\w.-]+/[\w.-]+@[0-9a-f]{40}$")
            self.assertIn(reference.split("@")[0], ALLOWED_ACTIONS)

    def test_t1_07_workflow_yaml_parses(self):
        try:
            import yaml
        except ImportError:
            self.skipTest("PyYAML is not installed; this check is a convenience")
        data = yaml.safe_load(text())
        self.assertEqual(sorted(data["jobs"]), sorted(JOBS))
        for name, job in data["jobs"].items():
            self.assertIn("runs-on", job, name)


if __name__ == "__main__":
    unittest.main()
