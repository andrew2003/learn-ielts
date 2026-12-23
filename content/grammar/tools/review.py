"""Build a review folder, record what the reviewer saw, score planted errors.

Usage:
  review.py folder <grammar> <empty dir> <code>... [--planted <file>] [--changed]
  review.py record <grammar> <review dir> <result.json>
  review.py score <planted file> <result.json>
"""

import datetime
import json
import re
import shutil
import sys
from pathlib import Path

import check_content

RUBRIC = "review-rubric.md"
CHANGED = "changed.json"
RECORD_BYTES = 32_768
# A change to one of these must also reach the shown options, or the plant is too obvious.
MIRRORED_IN_OPTIONS = ("accepted", "distractors")
FINDING_FIELDS = ("where", "criterion", "problem", "outcome", "reason")


class ReviewError(Exception):
    pass


def write_json(path, value):
    Path(path).write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def target_of(lesson, where):
    indexed = re.fullmatch(r"(examples|common_mistakes)\[(\d+)\]", where)
    if indexed:
        return lesson[indexed[1]][int(indexed[2])]
    for item in lesson["exercises"]:
        if item["id"] == where:
            return item
    return lesson[where]


def replace(value, old, new):
    """Replace the one occurrence of `old` in a string or list; `new` None removes a list item."""
    if value.count(old) != 1:
        raise ReviewError(f"{old!r} must occur exactly once in {value!r}")
    if isinstance(value, str):
        return value.replace(old, new)
    index = value.index(old)
    return value[:index] + ([] if new is None else [new]) + value[index + 1:]


def apply(lesson, entry):
    target = target_of(lesson, entry["where"])
    *parents, key = [int(part) if part.isdigit() else part for part in entry["field"].split(".")]
    for parent in parents:
        target = target[parent]
    target[key] = replace(target[key], entry["old"], entry["new"])
    if key in MIRRORED_IN_OPTIONS and entry["old"] in target.get("options", []):
        target["options"] = replace(target["options"], entry["old"], entry["new"])


def read_record(grammar, lesson):
    path = Path(grammar) / "reviews" / check_content.record_name(lesson)
    return check_content.load(path) if path.is_file() else {}


def build_folder(grammar, folder, codes, planted_path=None, changed=False):
    grammar, folder = Path(grammar), Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    if any(folder.iterdir()):
        raise ReviewError(f"{folder} is not empty")
    planted = check_content.load(planted_path) if planted_path else []
    differing = {}
    for code in codes:
        name = f"{code}.json"
        source = grammar / "topics" / name
        lesson = check_content.load(source)
        entries = [entry for entry in planted if entry["file"] == name]
        if entries:
            for entry in entries:
                apply(lesson, entry)
            write_json(folder / name, lesson)
        else:
            shutil.copyfile(source, folder / name)
        parts = check_content.stale_parts(lesson, read_record(grammar, lesson))
        if parts:
            differing[name] = parts
    if changed:
        write_json(folder / CHANGED, differing)
    shutil.copyfile(grammar / RUBRIC, folder / RUBRIC)


def rubric_version(grammar):
    text = (Path(grammar) / RUBRIC).read_text(encoding="utf-8")
    found = re.search(r"^Version: (\d+)$", text, flags=re.MULTILINE)
    if not found:
        raise ReviewError(f"{RUBRIC} has no `Version: N` line")
    return int(found[1])


def merged_orders(record, result, lesson, stale):
    """Earlier orders of unchanged exercises plus the ones of this pass."""
    reorders = {item["id"] for item in lesson["exercises"] if item["kind"] == "reorder"}
    orders = {
        key: list(value)
        for key, value in record.get("reorder_orders", {}).items()
        if key in reorders and key not in stale
    }
    for key, value in result.get("reorder_orders", {}).items():
        if key in reorders:
            listed = orders.setdefault(key, [])
            listed.extend(order for order in value if order not in listed)
    return orders


def new_record(grammar, folder, name, result, changed):
    lesson = check_content.load(folder / name)
    record = read_record(grammar, lesson)
    hashes = check_content.part_hashes(lesson)
    stale = check_content.stale_parts(lesson, record)
    listed = stale if changed is None else changed.get(name, [])
    parts = dict(record.get("parts", {}))
    for part in listed:
        if part in hashes:
            parts[part] = hashes[part]
        else:
            parts.pop(part, None)
    passes = record.get("passes", 0) + 1
    findings = list(record.get("findings", []))
    for finding in result["findings"]:
        if finding["file"] != name:
            continue
        kept = {key: finding[key] for key in FINDING_FIELDS if key in finding}
        findings.append({"pass": passes, **kept})
    updated = {
        "code": lesson["code"],
        "version": lesson["version"],
        "writer": "AI",
        "reviewer": "a different AI model",
        "rubric": rubric_version(grammar),
        "reviewed_at": datetime.date.today().isoformat(),
        "passes": passes,
        "parts": parts,
        "findings": findings,
        "reorder_orders": merged_orders(record, result, lesson, set(stale) & set(listed)),
    }
    problems = list(check_content.finding_problems(updated))
    if problems:
        raise ReviewError(f"{name}: {problems[0][0]}: {problems[0][1]}")
    text = json.dumps(updated, ensure_ascii=False, separators=(",", ":"))
    spaced = json.dumps(updated, ensure_ascii=False)
    if len(spaced.encode("utf-8")) > RECORD_BYTES:
        raise ReviewError(f"{name}: the record is larger than 32 KiB ({len(text)} characters)")
    return check_content.record_name(lesson), updated


def record(grammar, folder, result_path):
    grammar, folder = Path(grammar), Path(folder)
    result = check_content.load(result_path)
    changed = check_content.load(folder / CHANGED) if (folder / CHANGED).is_file() else None
    names = sorted(path.name for path in folder.glob("GR-*.json"))
    unknown = {finding["file"] for finding in result["findings"]} - set(names)
    if unknown:
        raise ReviewError(f"findings for files that were not reviewed: {sorted(unknown)}")
    records = [new_record(grammar, folder, name, result, changed) for name in names]
    (grammar / "reviews").mkdir(exist_ok=True)
    for name, value in records:
        write_json(grammar / "reviews" / name, value)


def score(planted, findings):
    """A planted error is caught by a finding with the same file and place."""
    places = {(finding["file"], finding["where"]) for finding in findings}
    caught = [entry["id"] for entry in planted if (entry["file"], entry["where"]) in places]
    return caught, [entry["id"] for entry in planted if entry["id"] not in caught]


def run(arguments):
    command, rest = arguments[0], arguments[1:]
    if command == "folder":
        changed = "--changed" in rest
        rest = [item for item in rest if item != "--changed"]
        planted = None
        if "--planted" in rest:
            index = rest.index("--planted")
            planted = rest[index + 1]
            del rest[index:index + 2]
        grammar, folder, *codes = rest
        if not codes:
            raise ValueError("no topic code")
        build_folder(grammar, folder, codes, planted, changed)
    elif command == "record":
        record(*rest)
    elif command == "score":
        planted_path, result_path = rest
        planted = check_content.load(planted_path)
        caught, missed = score(planted, check_content.load(result_path)["findings"])
        print(f"caught {len(caught)} / {len(planted)}; missed: {', '.join(missed) or 'none'}")
    else:
        raise ValueError(command)


def main(arguments):
    try:
        run(arguments)
    except (ValueError, TypeError, IndexError):
        print(__doc__)
        return 2
    except (ReviewError, OSError, KeyError) as error:
        print(f"error: {error}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
