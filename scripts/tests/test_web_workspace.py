import json
import re
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LOCK = ROOT / "pnpm-lock.yaml"
EXACT = re.compile(r"^\d+\.\d+\.\d+$")
WORKSPACE_LINK = "workspace:*"
DEPENDENCY_KEYS = ("dependencies", "devDependencies", "peerDependencies", "optionalDependencies")
PACKAGES = {
    "apps/web": "@learn-ielts/web",
    "packages/ui": "@learn-ielts/ui",
    "packages/api": "@learn-ielts/api",
}
MINIMATCH_ENTRY = re.compile(r"^  '?minimatch@([^':\s]+)'?:", re.MULTILINE)
MINIMATCH_VERSION = "9.0.9"


def package_files(root):
    root = Path(root)
    files = [root / "package.json"] if (root / "package.json").exists() else []
    files += sorted(root.glob("apps/*/package.json"))
    files += sorted(root.glob("packages/*/package.json"))
    return files


def declared(path):
    data = json.loads(Path(path).read_text())
    for key in DEPENDENCY_KEYS:
        for name, version in data.get(key, {}).items():
            yield path, name, version


def check_exact(root):
    errors = []
    if len(package_files(root)) < 2:
        errors.append("no workspace package.json found")
    for path in package_files(root):
        for _, name, version in declared(path):
            if version != WORKSPACE_LINK and not EXACT.match(version):
                errors.append(f"{path.parent.name}: {name} is {version}, not an exact version")
    return errors


def check_shared(root):
    seen = {}
    if len(package_files(root)) < 2:
        return ["no workspace package.json found"]
    for path in package_files(root):
        for _, name, version in declared(path):
            if version != WORKSPACE_LINK:
                seen.setdefault(name, set()).add(version)
    return [f"{name} has versions {sorted(v)}" for name, v in sorted(seen.items()) if len(v) > 1]


def check_identity(root):
    errors = []
    for folder, name in PACKAGES.items():
        data = json.loads((Path(root) / folder / "package.json").read_text())
        if data.get("name") != name:
            errors.append(f"{folder}: name is {data.get('name')}")
        if data.get("private") is not True:
            errors.append(f"{folder}: not private")
        if data.get("type") != "module":
            errors.append(f"{folder}: type is not module")
    root_data = json.loads((Path(root) / "package.json").read_text())
    if root_data.get("type") != "module":
        errors.append("root: type is not module")
    return errors


def write_package(root, folder, data):
    target = Path(root) / folder
    target.mkdir(parents=True, exist_ok=True)
    (target / "package.json").write_text(json.dumps(data))


class WorkspaceTest(unittest.TestCase):
    def test_dependency_versions_are_exact(self):
        self.assertEqual(check_exact(ROOT), [])

    def test_shared_versions_agree(self):
        self.assertEqual(check_shared(ROOT), [])

    def test_mismatch_is_detected(self):
        with tempfile.TemporaryDirectory() as folder:
            write_package(folder, ".", {"devDependencies": {"typescript": "6.0.3"}})
            write_package(folder, "apps/web", {"dependencies": {"react": "^19.3.1"}})
            write_package(folder, "packages/ui", {"devDependencies": {"typescript": "latest"}})
            write_package(folder, "packages/api", {"devDependencies": {"typescript": "6.0.2", "x": WORKSPACE_LINK}})
            self.assertEqual(len(check_exact(folder)), 2)
            self.assertEqual(check_shared(folder), ["typescript has versions ['6.0.2', '6.0.3', 'latest']"])

    def test_new_workspace_package_is_checked(self):
        with tempfile.TemporaryDirectory() as folder:
            write_package(folder, ".", {"devDependencies": {"typescript": "6.0.3"}})
            write_package(folder, "apps/admin", {"dependencies": {"react": "^18.0.0"}, "devDependencies": {"typescript": "6.0.2"}})
            self.assertEqual(len(check_exact(folder)), 1)
            self.assertEqual(check_shared(folder), ["typescript has versions ['6.0.2', '6.0.3']"])

    def test_missing_workspace_is_detected(self):
        with tempfile.TemporaryDirectory() as folder:
            self.assertNotEqual(check_exact(folder), [])
            self.assertNotEqual(check_shared(folder), [])

    def test_packages_are_private_and_named(self):
        self.assertEqual(check_identity(ROOT), [])

    def test_identity_mismatch_is_detected(self):
        with tempfile.TemporaryDirectory() as folder:
            write_package(folder, ".", {"type": "commonjs"})
            write_package(folder, "apps/web", {"name": "web", "private": True, "type": "module"})
            write_package(folder, "packages/ui", {"name": "@learn-ielts/ui", "type": "module"})
            write_package(folder, "packages/api", {"name": "@learn-ielts/api", "private": True, "type": "module"})
            self.assertEqual(len(check_identity(folder)), 3)

    def test_lock_has_one_minimatch(self):
        versions = set(MINIMATCH_ENTRY.findall(LOCK.read_text()))
        self.assertEqual(versions, {MINIMATCH_VERSION})


if __name__ == "__main__":
    unittest.main()
