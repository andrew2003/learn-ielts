import atexit
import json
import shutil
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from fixture_tools import build  # noqa: E402

FIXTURE = ROOT / "ielts-ai-test-1"
SOURCES = ("manifest.json", "test.json", "answers.json", "transcripts.json")

_cache = {}


def load(name, folder=FIXTURE):
    return json.loads((Path(folder) / name).read_text(encoding="utf-8"))


def temp_dir():
    path = Path(tempfile.mkdtemp())
    atexit.register(shutil.rmtree, path, True)
    return path


def copy_fixture():
    target = temp_dir() / "fixture"
    target.mkdir()
    for name in SOURCES:
        shutil.copy(FIXTURE / name, target / name)
    return target


def save(folder, name, data):
    (Path(folder) / name).write_text(json.dumps(data, indent=2), encoding="ascii")


def built():
    """Build the fixture once per test run into a temporary folder."""
    if "result" not in _cache:
        _cache["result"] = build.build_all(FIXTURE, temp_dir() / "out")
    return _cache["result"]
