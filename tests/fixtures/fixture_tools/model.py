"""Load and validate the sample test sources."""

import itertools
import json
import re
from pathlib import Path

from fixture_tools.audio import timeline

SOURCE_FILES = ("manifest.json", "test.json", "answers.json", "transcripts.json")

BANNED_WORDS = (
    "cambridge",
    "collins",
    "pearson",
    "barron",
    "longman",
    "macmillan",
    "oxford university press",
    "british council",
    "idp",
    "http",
    "www.",
)

LAYOUT = (
    ("form_completion", 1, 6),
    ("note_completion", 7, 10),
    ("multiple_choice", 11, 14),
    ("map_labelling", 15, 18),
    ("multiple_choice_many", 19, 20),
    ("short_answer", 21, 23),
    ("matching", 24, 27),
    ("sentence_completion", 28, 30),
    ("table_completion", 31, 35),
    ("diagram_labelling", 36, 38),
    ("note_completion", 39, 40),
)

ANSWER_KINDS = ("text", "number", "letter")
ACCEPT_REASONS = ("case_and_spaces", "variant")
REJECT_REASONS = ("over_word_limit", "misspelling", "wrong_answer", "duplicate_in_group")
SPEAKERS = ("A", "B", "narrator")
SENTENCES_PER_PART = (14, 30)
PART_SECONDS = (60, 150)
OK_LINE = "OK: 4 parts, 40 questions, label ai_generated"

_BRACKET = re.compile(r"\(([^()]*)\)")


def normalise(text):
    return " ".join(text.lower().split())


def count_words(text):
    return len(text.split())


def word_limit_tokens(limit):
    """Most whitespace-separated tokens an answer may have under a word limit."""
    return limit["max_words"] + (1 if limit["allow_number"] else 0)


def split_variants(raw):
    """Split a printed answer key entry into the accepted answers.

    `/` separates alternatives; text in brackets is optional, so each bracket gives a
    version with the text and a version without it.
    """
    if not raw.strip():
        raise ValueError("answer is empty")
    if raw.count("(") != raw.count(")"):
        raise ValueError(f"unbalanced brackets in {raw!r}")
    variants = []
    for alternative in raw.split("/"):
        if not alternative.strip():
            raise ValueError(f"empty alternative in {raw!r}")
        pieces = _BRACKET.split(alternative)
        fixed = pieces[0::2]
        optional = pieces[1::2]
        for keep in itertools.product((True, False), repeat=len(optional)):
            text = fixed[0]
            for flag, inner, after in zip(keep, optional, fixed[1:]):
                text += (inner if flag else "") + after
            text = " ".join(text.split())
            if text and text not in variants:
                variants.append(text)
    if not variants:
        raise ValueError(f"no answer left in {raw!r}")
    return variants


def load_sources(fixture_dir):
    """Return (sources, errors); sources maps the file stem to the parsed JSON."""
    fixture_dir = Path(fixture_dir)
    sources = {}
    errors = []
    for name in SOURCE_FILES:
        path = fixture_dir / name
        if not path.is_file():
            errors.append(f"{name}: file is missing")
            continue
        text = path.read_text(encoding="utf-8")
        if not text.isascii():
            bad = next(c for c in text if not c.isascii())
            errors.append(f"{name}: text must be ASCII only, found {bad!r}")
        lowered = text.lower()
        for word in BANNED_WORDS:
            if word in lowered:
                errors.append(f"{name}: contains the banned origin word {word!r}")
        try:
            sources[path.stem] = json.loads(text)
        except json.JSONDecodeError as problem:
            errors.append(f"{name}: not valid JSON ({problem})")
    return sources, errors


def _check_manifest(manifest, errors):
    expected = {
        "source_kind": "ai_generated",
        "trust": "unverified",
        "visibility": "private",
        "skill": "listening",
        "parts": 4,
        "questions": 40,
    }
    for key, value in expected.items():
        if key not in manifest:
            errors.append(f"manifest.json: {key} is missing")
        elif manifest[key] != value:
            errors.append(f"manifest.json: {key} must be {value!r}, found {manifest[key]!r}")
    for key in ("fixture_id", "label_en", "language", "author", "created", "text_origin"):
        if not str(manifest.get(key, "")).strip():
            errors.append(f"manifest.json: {key} is missing or empty")


def _check_items(test, errors):
    numbers = [item["number"] for item in test["items"]]
    for number in range(1, 41):
        count = numbers.count(number)
        if count == 0:
            errors.append(f"question {number} is missing from test.json items")
        elif count > 1:
            errors.append(f"question {number} appears {count} times in test.json items")
    for number in sorted(set(numbers) - set(range(1, 41))):
        errors.append(f"question {number} is outside 1 to 40")
    for item in test["items"]:
        if not str(item.get("prompt", "")).strip():
            errors.append(f"question {item['number']} has an empty prompt")


def _check_parts_and_groups(test, errors):
    parts = test["parts"]
    if [p.get("number") for p in parts] != [1, 2, 3, 4]:
        errors.append("test.json: parts must be numbered 1 to 4")
    for part in parts:
        expected = f"t1_audio{part.get('number')}.wav"
        if part.get("audio_file") != expected:
            errors.append(f"test.json: part {part.get('number')} audio_file must be {expected}")
    groups = test["groups"]
    layout = [(g.get("type"), g.get("first_question"), g.get("last_question")) for g in groups]
    if layout != list(LAYOUT):
        errors.append(f"test.json: group layout differs from the agreed table: {layout}")
    item_numbers = {item["number"] for item in test["items"]}
    for group in groups:
        first, last = group.get("first_question"), group.get("last_question")
        if not isinstance(first, int) or not isinstance(last, int):
            continue
        inside = {n for n in item_numbers if first <= n <= last}
        if len(inside) != last - first + 1:
            errors.append(f"group {group.get('id')}: items do not cover {first} to {last}")
        if not str(group.get("instruction", "")).strip():
            errors.append(f"group {group.get('id')}: instruction is empty")
        limit = group.get("word_limit")
        letter_type = group.get("type") in (
            "map_labelling",
            "multiple_choice_many",
            "matching",
            "diagram_labelling",
        )
        if letter_type and (limit is not None or not group.get("options")):
            errors.append(f"group {group.get('id')}: a letter group needs options and no word limit")
        if not letter_type and group.get("type") != "multiple_choice" and not limit:
            errors.append(f"group {group.get('id')}: a text group needs a word_limit")
        if group.get("type") in ("map_labelling", "diagram_labelling") and not group.get("drawing"):
            errors.append(f"group {group.get('id')}: a drawing is needed")
        if group.get("type") == "multiple_choice":
            for item in test["items"]:
                if first <= item["number"] <= last and not item.get("options"):
                    errors.append(f"question {item['number']}: options are missing")


def _group_of(test, number):
    for group in test["groups"]:
        if group["first_question"] <= number <= group["last_question"]:
            return group
    return None


def _check_answers(test, answers, transcripts, errors):
    by_number = {}
    for answer in answers["answers"]:
        number = answer["number"]
        if number in by_number:
            errors.append(f"answer {number} appears twice")
        by_number[number] = answer
    for number in range(1, 41):
        if number not in by_number:
            errors.append(f"answer {number} is missing from answers.json")
    sentence_ids = {
        s["id"]: (part["number"], s)
        for part in transcripts["parts"]
        for s in part["sentences"]
    }
    for number, answer in sorted(by_number.items()):
        label = f"answer {number}"
        if answer.get("kind") not in ANSWER_KINDS:
            errors.append(f"{label}: kind must be one of {ANSWER_KINDS}")
        try:
            expected = split_variants(answer["raw"])
        except ValueError as problem:
            errors.append(f"{label}: {problem}")
            continue
        if answer.get("variants") != expected:
            errors.append(f"{label}: variants {answer.get('variants')} differ from {expected}")
        accepted = {normalise(v) for v in expected}
        group = _group_of(test, number)
        limit = group.get("word_limit") if group else None
        for example in answer.get("must_accept", []):
            if example.get("reason") not in ACCEPT_REASONS:
                errors.append(f"{label}: unknown accept reason {example.get('reason')!r}")
            if normalise(example.get("given", "")) not in accepted:
                errors.append(f"{label}: accept example {example.get('given')!r} is not an answer")
        for example in answer.get("must_reject", []):
            reason = example.get("reason")
            given = example.get("given", "")
            if reason not in REJECT_REASONS:
                errors.append(f"{label}: unknown reject reason {reason!r}")
            if normalise(given) in accepted:
                errors.append(f"{label}: reject example {given!r} is an accepted answer")
            if reason == "over_word_limit":
                if not limit or count_words(given) <= word_limit_tokens(limit):
                    errors.append(f"{label}: {given!r} does not exceed the word limit")
            if reason == "duplicate_in_group":
                others = [
                    n
                    for n, a in by_number.items()
                    if n != number and a.get("either_order_group") == answer.get("either_order_group")
                ]
                pool = {normalise(v) for n in others for v in by_number[n].get("variants", [])}
                if answer.get("either_order_group") is None or normalise(given) not in pool:
                    errors.append(f"{label}: duplicate example {given!r} is not a group answer")
        ids = answer.get("evidence_sentence_ids", [])
        if not ids:
            errors.append(f"{label}: no evidence sentence")
        for sid in ids:
            if sid not in sentence_ids:
                errors.append(f"{label}: evidence sentence {sid} does not exist")
                continue
            part_number, sentence = sentence_ids[sid]
            if part_number != (number - 1) // 10 + 1:
                errors.append(f"{label}: evidence sentence {sid} is in the wrong part")
            if number not in sentence["evidence_for"]:
                errors.append(f"{label}: sentence {sid} does not list question {number}")
        if answer.get("kind") in ("text", "number") and ids:
            texts = [sentence_ids[s][1]["text"].lower() for s in ids if s in sentence_ids]
            if not any(v.lower() in t for v in expected for t in texts):
                errors.append(f"{label}: no evidence sentence contains an accepted answer")
    groups = {}
    for number, answer in by_number.items():
        gid = answer.get("either_order_group")
        if gid is not None:
            groups.setdefault(gid, []).append(number)
    for gid, members in sorted(groups.items()):
        members.sort()
        if len(members) != 2:
            errors.append(f"either-order group {gid} must have 2 questions, has {len(members)}")
            continue
        groups_of = {id(_group_of(test, n)) for n in members}
        if len(groups_of) != 1:
            errors.append(f"either-order group {gid} spans two question groups")
    return by_number


def _check_transcripts(transcripts, by_number, errors):
    parts = transcripts["parts"]
    if [p.get("number") for p in parts] != [1, 2, 3, 4]:
        errors.append("transcripts.json: parts must be numbered 1 to 4")
    first_index = {}
    for part in parts:
        number = part["number"]
        sentences = part["sentences"]
        low, high = SENTENCES_PER_PART
        if not low <= len(sentences) <= high:
            errors.append(f"part {number}: {len(sentences)} sentences, need {low} to {high}")
        _, duration = timeline(sentences)
        if not PART_SECONDS[0] * 1000 <= duration <= PART_SECONDS[1] * 1000:
            errors.append(f"part {number}: audio would last {duration} ms, outside 60 to 150 s")
        seen = set()
        for index, sentence in enumerate(sentences, start=1):
            sid = sentence["id"]
            if sid != f"p{number}s{index:02d}":
                errors.append(f"part {number}: sentence {index} has id {sid}")
            if sid in seen:
                errors.append(f"sentence id {sid} is duplicated")
            seen.add(sid)
            if sentence.get("speaker") not in SPEAKERS:
                errors.append(f"sentence {sid}: unknown speaker {sentence.get('speaker')!r}")
            if sentence["underlined"] != bool(sentence["evidence_for"]):
                errors.append(f"sentence {sid}: underlined must equal 'has evidence'")
            for question in sentence["evidence_for"]:
                first_index.setdefault(question, (number, index))
    for number in range(1, 41):
        if number not in first_index:
            errors.append(f"question {number} has no evidence sentence")
    for number in range(1, 40):
        if number not in first_index or number + 1 not in first_index:
            continue
        a, b = first_index[number], first_index[number + 1]
        if a[0] != b[0]:
            continue
        paired = (
            by_number.get(number, {}).get("either_order_group") is not None
            and by_number.get(number, {}).get("either_order_group")
            == by_number.get(number + 1, {}).get("either_order_group")
        )
        if a[1] > b[1] and not paired:
            errors.append(f"evidence for question {number + 1} comes before question {number}")


def validate(fixture_dir):
    """Return a list of error strings; an empty list means the fixture is valid."""
    sources, errors = load_sources(fixture_dir)
    sections = (
        ("manifest", lambda: _check_manifest(sources["manifest"], errors)),
        ("test", lambda: _check_items(sources["test"], errors)),
        ("test", lambda: _check_parts_and_groups(sources["test"], errors)),
    )
    for needed, run in sections:
        if needed in sources:
            _run_section(needed, run, errors)
    if all(name in sources for name in ("test", "answers", "transcripts")):
        holder = {}

        def answers_section():
            holder["by_number"] = _check_answers(
                sources["test"], sources["answers"], sources["transcripts"], errors
            )

        _run_section("answers", answers_section, errors)
        _run_section(
            "transcripts",
            lambda: _check_transcripts(sources["transcripts"], holder.get("by_number", {}), errors),
            errors,
        )
    return errors


def _run_section(name, run, errors):
    try:
        run()
    except (KeyError, TypeError, AttributeError, IndexError) as problem:
        errors.append(f"{name}: malformed data ({type(problem).__name__}: {problem})")
