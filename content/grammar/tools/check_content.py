"""Rules for a grammar content folder that the lesson loader does not have.

Usage: check_content.py <grammar folder>
Exit 0 clean, 1 with one line `file: where: message` per problem, 2 wrong usage.
"""

import hashlib
import json
import re
import sys
import unicodedata
from collections import Counter
from pathlib import Path

LEVELS = 4
TOPICS_PER_LEVEL = 15
MIN_FIX_ERROR = 2
# Levels whose lessons feed both grammar games; a round needs this many exercises of its kind.
GAME_READY_LEVELS = (2, 3, 4)
MIN_GAME_EXERCISES = 4
# `he's` is graded as `he is`, so it can never stand for `he has`.
IS_SUBJECTS = "he|she|it|there|here|that|what|who|where|how"
HAD_SUBJECTS = "i|you|we|they|he|she|it|there"
ADVERBS = "(?:(?:already|just|never|ever|also|recently|finally|yet|always|still) )*"
PARTICIPLES = frozenset(
    """been got gone done seen made left found lost met read come become begun taught bought
    brought thought felt kept slept spent sent built paid said told sold heard held won put cut
    taken written eaten given spoken broken chosen driven forgotten fallen ridden risen stolen
    hidden woken frozen bitten known grown flown thrown shown drawn worn sung swum drunk rung
    sat stood understood run had caught cost dealt fought hit hurt led lent let meant set shut
    sought""".split()
)
FULL_FORM_WORDS = {"en": "full form", "vi": "không viết tắt"}
SHORT_FORM_CODES = ("TEN-04", "TEN-06")
TYPED_SENTENCE_KINDS = ("fix_error", "combine", "rewrite")
PERCENTAGE = re.compile(r"(?<=\d)(?: ?%| per cent\b| percent\b)")
PERCENT_SPELLINGS = ("%", " per cent", " percent")
PERCENT_KINDS = ("fill_blank", "verb_form", "fix_error", "combine", "rewrite")
# A copy of the expansions of `services/learning/src/grammar/grade.rs`: a change goes to both.
FORMS = {
    "isn't": "is not", "aren't": "are not", "wasn't": "was not", "weren't": "were not",
    "don't": "do not", "doesn't": "does not", "didn't": "did not", "haven't": "have not",
    "hasn't": "has not", "hadn't": "had not", "won't": "will not", "wouldn't": "would not",
    "shouldn't": "should not", "couldn't": "could not", "mustn't": "must not",
    "needn't": "need not", "shan't": "shall not", "can't": "cannot", "let's": "let us",
    "i'm": "i am",
}
IS_BASES = frozenset(IS_SUBJECTS.split("|"))
SUFFIXES = (("'re", "are"), ("'ve", "have"), ("'ll", "will"), ("'m", "am"))
MARKS = ",;:.!?"
OUTCOMES = ("fixed", "rejected", "seeded")
LESSON_PARTS = ("title", "rule", "use_task", "sources")
LISTED_PARTS = ("examples", "common_mistakes")


def normalise(text):
    text = unicodedata.normalize("NFC", text).replace("\u2019", "'")
    return " ".join(text.split()).casefold().rstrip(".!? ")


def expand_word(word):
    if word in FORMS:
        return FORMS[word]
    if word.endswith("'s") and word[:-2] in IS_BASES:
        return f"{word[:-2]} is"
    for suffix, long in SUFFIXES:
        if word.endswith(suffix) and len(word) > len(suffix):
            return f"{word.removesuffix(suffix)} {long}"
    return word


def expand_token(token):
    core = token.rstrip(MARKS)
    tail = token[len(core) :]
    letters = core.removesuffix(".").split(".")
    if len(letters) >= 2 and all(len(letter) == 1 and letter.isalpha() for letter in letters):
        return "".join(letters) + tail.removeprefix(".")
    return expand_word(core) + tail


def graded(text):
    """The form the grader compares two answers in."""
    words = []
    for word in " ".join(expand_token(token) for token in normalise(text).split()).split():
        if words and not word.strip(MARKS):
            words[-1] += word
        elif words and words[-1] == "can" and word.rstrip(MARKS) == "not":
            words[-1] = f"cannot{word[len('not') :]}"
        else:
            words.append(word)
    return " ".join(words)


def missing_spellings(item):
    """Accepted answers with a percentage that are not listed in one of its spellings."""
    accepted = {normalise(answer) for answer in item["accepted"]}
    missing = []
    for answer in sorted(accepted):
        if not PERCENTAGE.search(answer):
            continue
        for spelling in PERCENT_SPELLINGS:
            other = PERCENTAGE.sub(spelling, answer)
            if other not in accepted and other not in missing:
                missing.append(other)
    return missing


def graded_problems(item):
    """Wrong options and wrong sentences that the grader would take as a right answer."""
    accepted = {graded(answer) for answer in item["accepted"]}
    wrong = list(item["distractors"])
    if item["kind"] == "fix_error":
        wrong.append(item["text"])
    for text in wrong:
        if graded(text) in accepted:
            yield f"{text!r} is graded as an accepted answer"


def part_values(lesson):
    """The reviewed parts of a lesson, named as the rubric's `where`."""
    values = {name: lesson[name] for name in LESSON_PARTS}
    for name in LISTED_PARTS:
        values.update({f"{name}[{index}]": item for index, item in enumerate(lesson[name])})
    values.update({item["id"]: item for item in lesson["exercises"]})
    return values


def part_hashes(lesson):
    def digest(value):
        text = json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        return hashlib.sha256(text.encode("utf-8")).hexdigest()[:16]

    return {name: digest(value) for name, value in part_values(lesson).items()}


def record_name(lesson):
    return f"{lesson['code']}-v{lesson['version']}.json"


def load(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def map_problems(root):
    topics = load(root / "topic-map.json")["topics"]
    levels = Counter(topic["code"].split("-")[1] for topic in topics)
    expected = {str(level): TOPICS_PER_LEVEL for level in range(1, LEVELS + 1)}
    if len({topic["code"] for topic in topics}) != LEVELS * TOPICS_PER_LEVEL or levels != expected:
        total = LEVELS * TOPICS_PER_LEVEL
        yield "topics", f"needs {total} different topics, {TOPICS_PER_LEVEL} in each level"


def is_participle(word):
    return word in PARTICIPLES or (len(word) >= 4 and word.endswith("ed"))


def perfect_matches(sentence, subjects, verb):
    """Each `<subject><verb> [adverbs] <participle>` of a normalised sentence; `verb` is a pattern."""
    pattern = rf"\b({subjects}){verb} {ADVERBS}([a-z]+)"
    return [found for found in re.finditer(pattern, sentence) if is_participle(found[2])]


def short_form_places(sentence):
    """Where `had` or `would` follows a pronoun and could be typed as `'d`, as (start, end)."""
    had = [found.end(1) for found in perfect_matches(sentence, HAD_SUBJECTS, " had")]
    places = [(start, start + len(" had")) for start in had]
    would = rf"\b(?:{HAD_SUBJECTS})( would)(?= )(?! not\b)"
    places += [found.span(1) for found in re.finditer(would, sentence)]
    return sorted(places)


def perfect_problems(item, codes):
    """Perfect-tense and conditional answers that the grader would mark wrong, or wrongly accept."""
    accepted = {normalise(answer) for answer in item["accepted"]}
    asks_full_form = all(
        words in normalise(item["instruction"][language])
        for language, words in FULL_FORM_WORDS.items()
    )
    for answer in item["accepted"]:
        sentence = normalise(answer)
        if not asks_full_form and perfect_matches(sentence, IS_SUBJECTS, " has(?: not|n't)?"):
            yield f"{answer!r} uses has: the instruction must ask for the full form in vi and en"
        before_been = re.search(rf"\b(?:{IS_SUBJECTS})'s (?:not )?{ADVERBS}been\b", sentence)
        short_has = set(codes) & set(SHORT_FORM_CODES) and perfect_matches(
            sentence, IS_SUBJECTS, "'s"
        )
        if before_been or short_has:
            yield f"{answer!r} is graded as `is`, it cannot stand for `has`"
        places = [] if asks_full_form else short_form_places(sentence)
        if len(places) > 1:
            yield f"{answer!r} has two short forms: the instruction must ask for the full form"
        elif places:
            start, end = places[0]
            short = f"{sentence[:start]}'d{sentence[end:]}"
            if short not in accepted:
                yield f"the short form {short!r} is not accepted"


def is_order_of(text, pieces):
    """Whether `text` is all of `pieces` in some order, punctuation included."""
    if not pieces:
        return not text
    return any(
        (text == piece or text.startswith(f"{piece} "))
        and is_order_of(text[len(piece) + 1 :], pieces[:index] + pieces[index + 1 :])
        for index, piece in enumerate(pieces)
    )


def reorder_problems(item):
    """Accepted orders that the pieces cannot build, or that a learner could not type."""
    if any("," in piece for piece in item["pieces"]):
        pieces = [normalise(piece) for piece in item["pieces"]]
        for answer in item["accepted"]:
            if not is_order_of(normalise(answer), pieces):
                yield f"the pieces cannot build {answer!r} with its punctuation"
        return
    accepted = {normalise(answer) for answer in item["accepted"]}
    for answer in item["accepted"]:
        if normalise(answer.replace(",", "")) not in accepted:
            yield f"the comma-free form of {answer!r} is not accepted"


def lesson_problems(lesson):
    exercises = lesson["exercises"]
    codes = lesson["error_codes"]
    for item in exercises:
        if item["error_code"] not in codes:
            yield item["id"], f"{item['error_code']} is not an error code of the lesson"
        if item["kind"] in TYPED_SENTENCE_KINDS:
            for message in perfect_problems(item, codes):
                yield item["id"], message
        if item["kind"] in PERCENT_KINDS:
            for answer in missing_spellings(item):
                yield item["id"], f"the percentage spelling {answer!r} is not accepted"
        for message in graded_problems(item):
            yield item["id"], message
        if item["kind"] != "reorder":
            continue
        if not item["error_code"].startswith("WOR-"):
            yield item["id"], "a reorder exercise needs a WOR- error code"
        for message in reorder_problems(item):
            yield item["id"], message
    kinds = Counter(item["kind"] for item in exercises)
    if any(code.startswith("WOR-") for code in codes) and not kinds["reorder"]:
        yield "exercises", "a topic with a WOR- code needs a reorder exercise"
    game_ready = lesson["level"] in GAME_READY_LEVELS
    min_fix_error = MIN_GAME_EXERCISES if game_ready else MIN_FIX_ERROR
    if kinds["fix_error"] < min_fix_error:
        yield "exercises", f"needs at least {min_fix_error} fix_error exercises"
    if game_ready and kinds["reorder"] < MIN_GAME_EXERCISES:
        yield "exercises", f"needs at least {MIN_GAME_EXERCISES} reorder exercises"


def stale_parts(lesson, record):
    """The parts whose current text is not the one the record holds."""
    current = part_hashes(lesson)
    recorded = record.get("parts", {})
    names = list(current) + [name for name in recorded if name not in current]
    return [name for name in names if current.get(name) != recorded.get(name)]


def finding_problems(record):
    for index, finding in enumerate(record["findings"]):
        where = f"findings[{index}]"
        outcome = finding.get("outcome")
        if outcome not in OUTCOMES:
            yield where, f"outcome must be one of {', '.join(OUTCOMES)}"
        elif outcome == "rejected" and not str(finding.get("reason", "")).strip():
            yield where, "a rejected finding needs a reason"


def order_problems(lesson, record):
    for item in lesson["exercises"]:
        if item["kind"] != "reorder":
            continue
        orders = record["reorder_orders"].get(item["id"])
        if not orders:
            yield item["id"], "has no list of reorder orders"
            continue
        accepted = {normalise(answer) for answer in item["accepted"]}
        for order in orders:
            if isinstance(order, dict):
                if not str(order.get("not_accepted_reason", "")).strip():
                    yield item["id"], "an order that is not accepted needs a reason"
            elif normalise(order) not in accepted:
                yield item["id"], f"listed order is not accepted: {order!r}"


def check_lesson(root, path):
    """Every problem of one lesson and of its record, as (file, where, message)."""
    name = f"topics/{path.name}"
    lesson = load(path)
    for where, message in lesson_problems(lesson):
        yield name, where, message
    record_file = f"reviews/{record_name(lesson)}"
    if not (root / record_file).is_file():
        yield record_file, "(file)", "the lesson has no review record"
        return
    record = load(root / record_file)
    for key in ("code", "version"):
        if record.get(key) != lesson[key]:
            yield record_file, key, "differs from the lesson"
    for part in stale_parts(lesson, record):
        yield name, part, "differs from the text that was reviewed"
    for where, message in finding_problems(record):
        yield record_file, where, message
    for where, message in order_problems(lesson, record):
        yield record_file, where, message


def check(root):
    root = Path(root)
    problems = []

    def collect(name, found):
        try:
            problems.extend(f"{file}: {where}: {message}" for file, where, message in found())
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
            problems.append(f"{name}: (file): cannot be read: {error!r}")

    collect(
        "topic-map.json",
        lambda: [("topic-map.json", *problem) for problem in map_problems(root)],
    )
    for path in sorted((root / "topics").glob("*.json")):
        collect(f"topics/{path.name}", lambda path=path: list(check_lesson(root, path)))
    return problems


def main(arguments):
    if len(arguments) != 1 or not Path(arguments[0], "topics").is_dir():
        print(__doc__)
        return 2
    problems = check(arguments[0])
    for problem in problems:
        print(problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
