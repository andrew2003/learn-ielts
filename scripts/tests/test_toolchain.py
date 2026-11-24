import json
import os
import re
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SHIMS = Path.home() / ".local" / "share" / "mise" / "shims"
INSTALLS = Path.home() / ".local" / "share" / "mise" / "installs"
LOCK = ROOT / "pnpm-lock.yaml"
EXACT = re.compile(r"^\d+\.\d+\.\d+$")
TIMEOUT = 120


def load_toml(path):
    with open(path, "rb") as handle:
        return tomllib.load(handle)


def check_rust(path):
    errors = []
    toolchain = load_toml(path).get("toolchain", {})
    if not EXACT.match(str(toolchain.get("channel", ""))):
        errors.append("rust channel is not an exact version")
    for component in ("rustfmt", "clippy"):
        if component not in toolchain.get("components", []):
            errors.append(f"rust component {component} missing")
    return errors


def check_mise(path):
    errors = []
    tools = load_toml(path).get("tools", {})
    for name in ("node", "pnpm"):
        if not EXACT.match(str(tools.get(name, ""))):
            errors.append(f"{name} is not an exact version")
    if "rust" in tools:
        errors.append("rust must not be managed by mise")
    return errors


def check_package(mise_path, package_path):
    tools = load_toml(mise_path).get("tools", {})
    package = json.loads(Path(package_path).read_text())
    errors = []
    if package.get("engines", {}).get("node") != tools.get("node"):
        errors.append("engines.node differs from mise node")
    if package.get("packageManager") != f"pnpm@{tools.get('pnpm')}":
        errors.append("packageManager differs from mise pnpm")
    return errors


def child_env(path_entries=None):
    env = {k: v for k, v in os.environ.items() if k != "RUSTUP_TOOLCHAIN" and not k.startswith("MISE_")}
    if path_entries is not None:
        env["PATH"] = os.pathsep.join(str(entry) for entry in path_entries)
    return env


def base_path():
    return [p for p in os.environ["PATH"].split(os.pathsep) if p and Path(p) != SHIMS]


def run(command, cwd, path_entries):
    try:
        result = subprocess.run(command, cwd=cwd, env=child_env(path_entries), capture_output=True, text=True, timeout=TIMEOUT, check=False)
    except FileNotFoundError:
        return 127, ""
    return result.returncode, result.stdout.strip()


def installs_listing():
    return sorted(f"{tool.name}/{entry.name}" for tool in INSTALLS.iterdir() if tool.is_dir() for entry in tool.iterdir())


class PinnedFilesTest(unittest.TestCase):
    def test_rust_channel_is_exact(self):
        self.assertEqual(check_rust(ROOT / "rust-toolchain.toml"), [])

    def test_mise_versions_are_exact(self):
        self.assertEqual(check_mise(ROOT / "mise.toml"), [])

    def test_package_json_matches_mise(self):
        self.assertEqual(check_package(ROOT / "mise.toml", ROOT / "package.json"), [])

    def test_mismatch_is_detected(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            rust = folder / "rust-toolchain.toml"
            mise = folder / "mise.toml"
            package = folder / "package.json"
            rust.write_text('[toolchain]\nchannel = "stable"\ncomponents = ["rustfmt"]\n')
            self.assertEqual(len(check_rust(rust)), 2)
            rust.write_text('[toolchain]\nchannel = "1.2.3"\ncomponents = ["clippy"]\n')
            self.assertEqual(check_rust(rust), ["rust component rustfmt missing"])
            rust.write_text('[toolchain]\nchannel = "1.2.3"\ncomponents = ["rustfmt"]\n')
            self.assertEqual(check_rust(rust), ["rust component clippy missing"])
            rust.write_text('[toolchain]\nchannel = "latest"\ncomponents = ["rustfmt", "clippy"]\n')
            self.assertEqual(check_rust(rust), ["rust channel is not an exact version"])
            mise.write_text('[tools]\nnode = "latest"\npnpm = "1.2"\nrust = "1.0.0"\n')
            self.assertEqual(len(check_mise(mise)), 3)
            mise.write_text('[tools]\nnode = "1.2.3"\npnpm = "4.5.6"\n')
            package.write_text(json.dumps({"packageManager": "pnpm@4.5.7", "engines": {"node": "1.2.4"}}))
            self.assertEqual(len(check_package(mise, package)), 2)
            package.write_text(json.dumps({"packageManager": "pnpm@4.5.6", "engines": {"node": "1.2.3"}}))
            self.assertEqual(check_package(mise, package), [])


class ShimTest(unittest.TestCase):
    def require_tools(self):
        self.assertTrue((SHIMS / "node").is_file(), "node shim is missing")
        self.assertTrue(INSTALLS.is_dir(), "mise installs folder is missing")

    def pinned(self):
        tools = load_toml(ROOT / "mise.toml")["tools"]
        channel = load_toml(ROOT / "rust-toolchain.toml")["toolchain"]["channel"]
        return tools["node"], tools["pnpm"], channel

    def test_inside_repo_uses_pinned_versions(self):
        self.require_tools()
        self.assertTrue(LOCK.is_file(), "pnpm-lock.yaml is missing")
        lock_before = LOCK.read_bytes()
        node, pnpm, rust = self.pinned()
        path = [SHIMS, *base_path()]
        for folder in (ROOT, ROOT / "scripts"):
            self.assertEqual(run(["node", "-v"], folder, path), (0, f"v{node}"))
            self.assertEqual(run(["pnpm", "-v"], folder, path), (0, pnpm))
            code, out = run(["rustc", "-V"], folder, path)
            self.assertEqual(code, 0)
            self.assertTrue(out.startswith(f"rustc {rust} "), out)
        self.assertTrue(LOCK.is_file(), "pnpm-lock.yaml is missing after the run")
        self.assertEqual(LOCK.read_bytes(), lock_before)

    def test_outside_repo_uses_system_node(self):
        self.require_tools()
        with tempfile.TemporaryDirectory() as folder:
            before = installs_listing()
            with_shims = run(["node", "-v"], folder, [SHIMS, *base_path()])
            without_shims = run(["node", "-v"], folder, base_path())
            self.assertEqual(with_shims, without_shims)
            only_shims = run(["node", "-v"], folder, [SHIMS])
            self.assertNotEqual(only_shims[0], 0)
            self.assertEqual(installs_listing(), before)


if __name__ == "__main__":
    unittest.main()
