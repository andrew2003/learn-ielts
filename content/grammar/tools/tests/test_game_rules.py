"""Rules that keep the grammar games playable and typed perfect-tense answers gradeable."""

import unittest

from tests import support
from tests.test_check_content import run

FIX = support.exercise(3, "fix_error", text="He are here.", accepted=["He is here."])
FULL = {"vi": "Viết lại, không viết tắt.", "en": "Write the full form."}


def rule_lines(folder):
    _, output = run(folder.root)
    return [line for line in output.splitlines() if "no review record" not in line]


def with_games(fix_errors, reorders, level=2):
    def mutate(lesson):
        lesson["level"] = level
        others = [item for item in lesson["exercises"] if item["kind"] == "choose_answer"]
        items = [dict(FIX) for _ in range(fix_errors)]
        items += [dict(lesson["exercises"][1]) for _ in range(reorders)]
        items += [dict(others[0]) for _ in range(12 - len(items))]
        for number, item in enumerate(items, start=1):
            item["id"] = f"GR-1-01-E{number:02d}"
        lesson["exercises"] = items

    return mutate


class Lessons(unittest.TestCase):
    def setUp(self):
        self.folder = support.Folder(self)

    def lines_for(self, kind, accepted, instruction=None, codes=("SVA-02", "WOR-01")):
        def mutate(lesson):
            lesson["error_codes"] = list(codes)
            item = support.exercise(5, kind, accepted=accepted, error_code=codes[0])
            if instruction:
                item["instruction"] = instruction
            lesson["exercises"][4] = item
            for other in lesson["exercises"]:
                if other["error_code"] not in codes:
                    other["error_code"] = codes[0]

        self.folder.lesson.write_text(self.original, encoding="utf-8")
        self.folder.change(mutate)
        return [line for line in rule_lines(self.folder) if "GR-1-01-E05" in line]


class GameReadyTest(Lessons):
    def test_f08_r09_level_2_needs_four_of_each_game_kind(self):
        original = self.folder.lesson.read_text(encoding="utf-8")
        cases = [((3, 4), ["fix_error"]), ((4, 3), ["reorder"]), ((4, 4), [])]
        for counts, missing in cases:
            with self.subTest(counts=counts):
                self.folder.lesson.write_text(original, encoding="utf-8")
                self.folder.change(with_games(*counts))
                self.assertEqual(
                    rule_lines(self.folder),
                    [
                        f"topics/GR-1-01.json: exercises: needs at least 4 {kind} exercises"
                        for kind in missing
                    ],
                )
        self.folder.lesson.write_text(original, encoding="utf-8")
        self.folder.change(with_games(2, 1, level=1))
        self.assertEqual(rule_lines(self.folder), [])


class PerfectTenseTest(Lessons):
    def setUp(self):
        super().setUp()
        self.original = self.folder.lesson.read_text(encoding="utf-8")

    def test_f08_r02_has_after_a_pronoun_asks_for_the_full_form(self):
        for answer in ("She has finished it.", "He has already left.", "What has happened?"):
            with self.subTest(answer):
                self.assertTrue(self.lines_for("rewrite", [answer]))
                self.assertEqual(self.lines_for("rewrite", [answer], FULL), [])
        for answer in ("She has a car.", "She has a red bag.", "Lan has finished it."):
            with self.subTest(answer):
                self.assertEqual(self.lines_for("rewrite", [answer]), [])
        half = {"vi": "Viết lại.", "en": "Write the full form."}
        self.assertTrue(self.lines_for("combine", ["It has gone."], half))

    def test_f08_r02_the_is_short_form_is_never_listed_for_has(self):
        for code in ("TEN-04", "TEN-06"):
            with self.subTest(code):
                codes = (code, "WOR-01")
                self.assertTrue(
                    self.lines_for("rewrite", ["She\u2019s finished it."], FULL, codes)
                )
                self.assertTrue(self.lines_for("fix_error", ["He's just been."], FULL, codes))
                self.assertEqual(
                    self.lines_for("rewrite", ["Lan's finished it."], FULL, codes), []
                )
        self.assertEqual(self.lines_for("rewrite", ["He's interested in music."]), [])

    def test_f08_r02_had_needs_its_short_form(self):
        self.assertTrue(self.lines_for("rewrite", ["We had left."]))
        self.assertTrue(self.lines_for("rewrite", ["They had already gone.", "They'd left."]))
        self.assertEqual(self.lines_for("rewrite", ["We had left.", "We\u2019d left."]), [])
        self.assertEqual(self.lines_for("rewrite", ["I had breakfast."]), [])
        self.assertEqual(self.lines_for("rewrite", ["Lan had left."]), [])
        self.assertEqual(self.lines_for("fill_blank", ["had left"]), [])


if __name__ == "__main__":
    unittest.main()
