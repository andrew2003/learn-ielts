import json
import unittest

from fixture_tools import font5x7, model
from tests.common import FIXTURE, SOURCES, copy_fixture, load, save

EXPECTED_LAYOUT = [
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
]


def answers_by_number():
    return {a["number"]: a for a in load("answers.json")["answers"]}


def mentions(errors, text):
    return any(text in e for e in errors)


class ManifestTests(unittest.TestCase):
    def test_f01_r20_manifest_says_ai_written(self):
        manifest = load("manifest.json")
        self.assertEqual(manifest["source_kind"], "ai_generated")
        self.assertEqual(manifest["trust"], "unverified")
        self.assertEqual(manifest["visibility"], "private")
        self.assertTrue(manifest["author"].strip())
        self.assertTrue(manifest["text_origin"].strip())
        self.assertEqual(model.validate(FIXTURE), [])

    def test_f01_r20_check_fails_without_the_label(self):
        folder = copy_fixture()
        manifest = load("manifest.json", folder)
        del manifest["source_kind"]
        save(folder, "manifest.json", manifest)
        self.assertTrue(mentions(model.validate(folder), "source_kind"))
        manifest["source_kind"] = "official"
        save(folder, "manifest.json", manifest)
        self.assertTrue(mentions(model.validate(folder), "source_kind"))


class QuestionTests(unittest.TestCase):
    def test_f01_r19_forty_questions_four_parts(self):
        test = load("test.json")
        self.assertEqual([p["number"] for p in test["parts"]], [1, 2, 3, 4])
        numbers = sorted(i["number"] for i in test["items"])
        self.assertEqual(numbers, list(range(1, 41)))
        for part in range(1, 5):
            self.assertEqual(len([n for n in numbers if (n - 1) // 10 + 1 == part]), 10)
        self.assertEqual(sorted(a["number"] for a in load("answers.json")["answers"]), numbers)

    def test_f01_r19_check_fails_with_thirty_nine(self):
        folder = copy_fixture()
        test = load("test.json", folder)
        test["items"] = [i for i in test["items"] if i["number"] != 40]
        save(folder, "test.json", test)
        self.assertTrue(mentions(model.validate(folder), "question 40 is missing"))
        test["items"].append(dict(test["items"][4]))
        save(folder, "test.json", test)
        self.assertTrue(mentions(model.validate(folder), "question 5 appears 2 times"))

    def test_f01_r19_all_group_types_present(self):
        groups = load("test.json")["groups"]
        layout = [(g["type"], g["first_question"], g["last_question"]) for g in groups]
        self.assertEqual(layout, EXPECTED_LAYOUT)
        self.assertEqual(len({g["type"] for g in groups}), 10)
        for group in groups:
            if group["type"] in ("map_labelling", "diagram_labelling"):
                shapes = [s["shape"] for s in group["drawing"]]
                self.assertGreaterEqual(shapes.count("rect"), 6)

    def test_f01_r19_no_book_text_markers(self):
        folder = copy_fixture()
        test = load("test.json", folder)
        test["items"][0]["prompt"] += " Cambridge"
        save(folder, "test.json", test)
        self.assertTrue(mentions(model.validate(folder), "cambridge"))
        for name in SOURCES:
            text = (FIXTURE / name).read_text(encoding="utf-8").lower()
            self.assertTrue(text.isascii(), name)
            for word in model.BANNED_WORDS:
                self.assertNotIn(word, text, name)

    def test_f01_r19_binaries_are_git_ignored(self):
        rules = (FIXTURE / "generated" / ".gitignore").read_text().split()
        self.assertEqual(rules, ["*", "!.gitignore"])

    def test_f01_r19_source_folder_has_no_binary_files(self):
        for path in FIXTURE.rglob("*"):
            if path.is_file() and "generated" not in path.relative_to(FIXTURE).parts:
                self.assertIn(path.suffix, (".json",), str(path))


class AnswerTests(unittest.TestCase):
    def test_f01_r18_split_variants_table(self):
        table = {
            "colour/color": ["colour", "color"],
            "(the) station": ["the station", "station"],
            "25(th)": ["25th", "25"],
            "twelve/12": ["twelve", "12"],
            "a/b/c": ["a", "b", "c"],
            "(a) guide/tour guide": ["a guide", "guide", "tour guide"],
            "Dover": ["Dover"],
            "a (very) (big) house": ["a very big house", "a very house", "a big house", "a house"],
        }
        for raw, expected in table.items():
            self.assertEqual(model.split_variants(raw), expected, raw)
        for bad in ("", "  ", "a//b", "(the", "()"):
            with self.assertRaises(ValueError, msg=repr(bad)):
                model.split_variants(bad)

    def test_f01_r18_fixture_has_slash_and_bracket_answers(self):
        answers = list(answers_by_number().values())
        slash = [a for a in answers if "/" in a["raw"]]
        bracket = [a for a in answers if "(" in a["raw"]]
        self.assertGreaterEqual(len(slash), 3)
        self.assertGreaterEqual(len(bracket), 3)
        self.assertTrue(any(a["variants"][0].replace("our", "or") == a["variants"][1] for a in slash))
        self.assertTrue(any(a["variants"][-1].isdigit() for a in slash))
        self.assertTrue(any(" " in v for a in slash for v in a["variants"]))
        self.assertTrue(any(a["raw"].endswith("(th)") for a in bracket))
        for answer in answers:
            self.assertEqual(answer["variants"], model.split_variants(answer["raw"]), answer["number"])

    def test_f02_r11_two_either_order_groups(self):
        answers = answers_by_number()
        for first, second in ((19, 20), (39, 40)):
            group = answers[first]["either_order_group"]
            self.assertIsNotNone(group)
            self.assertEqual(answers[second]["either_order_group"], group)
            reasons = [r["reason"] for r in answers[second]["must_reject"]]
            self.assertIn("duplicate_in_group", reasons)
        self.assertEqual(answers[19]["kind"], "letter")
        self.assertEqual(answers[39]["kind"], "text")
        others = [n for n, a in answers.items() if a["either_order_group"] and n not in (19, 20, 39, 40)]
        self.assertEqual(others, [])

    def test_f02_r06_word_limit_examples(self):
        test = load("test.json")
        limits = [g["word_limit"] for g in test["groups"] if g["word_limit"]]
        self.assertEqual({lim["max_words"] for lim in limits}, {1, 2, 3})
        self.assertTrue(any(lim["allow_number"] for lim in limits))
        over = []
        for number, answer in answers_by_number().items():
            group = next(g for g in test["groups"] if g["first_question"] <= number <= g["last_question"])
            for example in answer["must_reject"]:
                if example["reason"] == "over_word_limit":
                    over.append(example)
                    allowed = group["word_limit"]["max_words"]
                    self.assertGreater(len(example["given"].split()), allowed)
        self.assertGreaterEqual(len(over), 3)

    def test_f02_r15_accept_and_reject_examples(self):
        def count(key, reason):
            return sum(1 for a in answers_by_number().values() for e in a[key] if e["reason"] == reason)

        self.assertGreaterEqual(count("must_accept", "case_and_spaces"), 3)
        self.assertGreaterEqual(count("must_accept", "variant"), 2)
        self.assertGreaterEqual(count("must_reject", "misspelling"), 3)
        self.assertGreaterEqual(count("must_reject", "wrong_answer"), 2)

    def test_f02_r15_bad_examples_are_caught(self):
        folder = copy_fixture()
        answers = load("answers.json", folder)
        answers["answers"][0]["must_reject"].append({"given": "Fennimore", "reason": "misspelling"})
        answers["answers"][0]["must_accept"].append({"given": "Smith", "reason": "variant"})
        answers["answers"][1]["variants"] = ["watercolour"]
        save(folder, "answers.json", answers)
        errors = model.validate(folder)
        self.assertTrue(mentions(errors, "reject example 'Fennimore'"))
        self.assertTrue(mentions(errors, "accept example 'Smith'"))
        self.assertTrue(mentions(errors, "answer 2: variants"))


class EvidenceTests(unittest.TestCase):
    def test_f01_r17_evidence_sentences_exist(self):
        sentences = {}
        position = {}
        for part in load("transcripts.json")["parts"]:
            for index, sentence in enumerate(part["sentences"]):
                sentences[sentence["id"]] = sentence
                position[sentence["id"]] = index
                self.assertEqual(sentence["underlined"], bool(sentence["evidence_for"]))
        answers = answers_by_number()
        previous = -1
        for number in range(1, 41):
            answer = answers[number]
            self.assertTrue(answer["evidence_sentence_ids"], number)
            text = " ".join(sentences[s]["text"] for s in answer["evidence_sentence_ids"]).lower()
            if answer["kind"] != "letter":
                self.assertTrue(any(v.lower() in text for v in answer["variants"]), number)
            index = position[answer["evidence_sentence_ids"][0]]
            if number % 10 == 1:
                previous = -1
            swapped_pair = number in (20, 40)
            self.assertTrue(index >= previous or swapped_pair, number)
            previous = index

    def test_f01_r17_shifted_evidence_is_caught(self):
        folder = copy_fixture()
        transcripts = load("transcripts.json", folder)
        sentences = transcripts["parts"][0]["sentences"]
        sentences[4]["text"] = "My surname is hidden."
        save(folder, "transcripts.json", transcripts)
        self.assertTrue(mentions(model.validate(folder), "answer 1: no evidence sentence contains"))
        transcripts = load("transcripts.json", folder)
        s = transcripts["parts"][0]["sentences"]
        s[6]["evidence_for"], s[7]["evidence_for"] = s[7]["evidence_for"], s[6]["evidence_for"]
        s[6]["underlined"], s[7]["underlined"] = True, True
        save(folder, "transcripts.json", transcripts)
        self.assertTrue(mentions(model.validate(folder), "comes before"))

    def test_f01_r17_every_part_has_enough_sentences(self):
        for part in load("transcripts.json")["parts"]:
            self.assertTrue(14 <= len(part["sentences"]) <= 30)


class FontTests(unittest.TestCase):
    def test_f01_r25_font_covers_all_used_characters(self):
        from tests.common import built

        used = ""
        for name in SOURCES:
            used += json.dumps(load(name))
        for page in built().pages:
            used += page.text()
        self.assertEqual(font5x7.covers(used), [])
        seen = {}
        for code in range(32, 127):
            rows = font5x7.GLYPHS[code]
            self.assertEqual(len(rows), 7)
            self.assertTrue(all(0 <= r < 32 for r in rows))
            self.assertNotIn(rows, seen, f"{chr(code)!r} equals {seen.get(rows)!r}")
            seen[rows] = chr(code)
