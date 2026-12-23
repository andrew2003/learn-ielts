import copy
import json
import tempfile
from pathlib import Path

GRAMMAR = Path(__file__).resolve().parents[2]


def both(text):
    return {"vi": f"{text} (vi)", "en": text}


def exercise(number, kind="fill_blank", **extra):
    item = {
        "id": f"GR-1-01-E{number:02d}",
        "kind": kind,
        "instruction": both("Do it"),
        "text": "She ___ here.",
        "options": [],
        "pieces": [],
        "accepted": ["is"],
        "distractors": [],
        "explanation": both("Because"),
        "error_code": "SVA-02",
    }
    item.update(extra)
    return item


def lesson():
    exercises = [
        exercise(1, "choose_answer", options=["are", "is"], distractors=["are"]),
        exercise(
            2,
            "reorder",
            text="she / is / at home",
            pieces=["she", "is", "at home"],
            accepted=["She is at home."],
            error_code="WOR-01",
        ),
        exercise(3, "fix_error", text="He are here.", accepted=["He is here."]),
        exercise(4, "fix_error", text="I is here.", accepted=["I am here."]),
    ]
    exercises += [exercise(number) for number in range(5, 13)]
    return copy.deepcopy(
        {
            "code": "GR-1-01",
            "level": 1,
            "title": both("Title"),
            "error_codes": ["SVA-02", "WOR-01"],
            "prerequisites": [],
            "version": 1,
            "origin": "ai_checked",
            "reviewer": None,
            "examples": [{"sentence": "He is here.", "translation_vi": "vi"}] * 3,
            "rule": both("Rule"),
            "common_mistakes": [{"wrong": "He are.", "right": "He is.", "note": both("Note")}] * 2,
            "exercises": exercises,
            "use_task": both("Write two sentences"),
            "sources": [{"title": "T", "url": "https://example.org/a", "licence": "CC BY-SA 4.0"}],
        }
    )


def topic_map():
    return {
        "topics": [
            {"code": f"GR-{level}-{number:02d}", "title": both("T"), "error_codes": ["SVA-02"],
             "prerequisites": []}
            for level in range(1, 5)
            for number in range(1, 16)
        ]
    }


def write_json(path, value):
    Path(path).write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def load_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


class Folder:
    """A small grammar folder with one lesson, removed when the test ends."""

    def __init__(self, test):
        temporary = tempfile.TemporaryDirectory()
        test.addCleanup(temporary.cleanup)
        self.base = Path(temporary.name)
        self.root = self.base / "grammar"
        (self.root / "topics").mkdir(parents=True)
        (self.root / "reviews").mkdir()
        write_json(self.root / "topic-map.json", topic_map())
        (self.root / "review-rubric.md").write_text("# Rubric\n\nVersion: 3\n", encoding="utf-8")
        self.lesson = self.root / "topics" / "GR-1-01.json"
        self.record = self.root / "reviews" / "GR-1-01-v1.json"
        write_json(self.lesson, lesson())

    def change(self, mutate):
        value = load_json(self.lesson)
        mutate(value)
        write_json(self.lesson, value)

    def empty_dir(self, name):
        path = self.base / name
        path.mkdir()
        return path

    def result(self, findings=(), orders=None):
        if orders is None:
            orders = {"GR-1-01-E02": ["She is at home."]}
        path = self.base / "result.json"
        write_json(path, {"findings": list(findings), "reorder_orders": orders})
        return path
