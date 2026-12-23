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


class LevelThreeGameTest(Lessons):
    def test_f08_r09_level_3_needs_four_of_each_game_kind(self):
        original = self.folder.lesson.read_text(encoding="utf-8")
        cases = [((3, 4), 3, ["fix_error"]), ((4, 3), 3, ["reorder"]), ((4, 4), 3, [])]
        for counts, level, missing in cases:
            with self.subTest(counts=counts, level=level):
                self.folder.lesson.write_text(original, encoding="utf-8")
                self.folder.change(with_games(*counts, level=level))
                self.assertEqual(
                    rule_lines(self.folder),
                    [
                        f"topics/GR-1-01.json: exercises: needs at least 4 {kind} exercises"
                        for kind in missing
                    ],
                )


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

    def test_f08_r02_has_not_asks_for_the_full_form(self):
        for answer in ("He has not finished.", "He hasn't finished."):
            with self.subTest(answer):
                self.assertTrue(self.lines_for("rewrite", [answer]))
                self.assertEqual(self.lines_for("rewrite", [answer], FULL), [])
        self.assertEqual(self.lines_for("rewrite", ["They had not finished."]), [])

    def test_f08_r02_is_is_never_listed_before_been(self):
        codes = ("PAS-01", "WOR-01")
        for answer in ("It's been built.", "There\u2019s not yet been a test.",
                       "He's already been told."):
            with self.subTest(answer):
                self.assertTrue(self.lines_for("rewrite", [answer], FULL, codes))
        self.assertEqual(self.lines_for("rewrite", ["It's made of wood."], codes=codes), [])
        self.assertEqual(self.lines_for("rewrite", ["Lan's been told."], codes=codes), [])

    def test_f08_r02_would_needs_its_short_form(self):
        self.assertTrue(self.lines_for("rewrite", ["I would go."]))
        self.assertEqual(self.lines_for("rewrite", ["I would go.", "I\u2019d go."]), [])
        self.assertEqual(self.lines_for("rewrite", ["I would go."], FULL), [])
        for answer in ("I would not go.", "I wouldn't go.", "Lan would go."):
            with self.subTest(answer):
                self.assertEqual(self.lines_for("rewrite", [answer]), [])
        self.assertEqual(self.lines_for("fill_blank", ["would go"]), [])

    def test_f08_r02_two_short_forms_need_the_full_form(self):
        answers = [
            "If I had known I would have gone.",
            "If I'd known I would have gone.",
            "If I had known I'd have gone.",
        ]
        lines = self.lines_for("rewrite", answers)
        self.assertTrue(any("must ask for the full form" in line for line in lines))
        self.assertEqual(self.lines_for("rewrite", answers, FULL), [])


class LevelFourGameTest(Lessons):
    def test_f08_r09_level_4_needs_four_of_each_game_kind(self):
        original = self.folder.lesson.read_text(encoding="utf-8")
        cases = [((3, 4), ["fix_error"]), ((4, 3), ["reorder"]), ((4, 4), [])]
        for counts, missing in cases:
            with self.subTest(counts=counts):
                self.folder.lesson.write_text(original, encoding="utf-8")
                self.folder.change(with_games(*counts, level=4))
                self.assertEqual(
                    rule_lines(self.folder),
                    [
                        f"topics/GR-1-01.json: exercises: needs at least 4 {kind} exercises"
                        for kind in missing
                    ],
                )


class GradedTextTest(Lessons):
    def setUp(self):
        super().setUp()
        self.original = self.folder.lesson.read_text(encoding="utf-8")

    def test_f08_r08_a_percentage_is_listed_in_every_spelling(self):
        lines = self.lines_for("rewrite", ["It rose to 25%."])
        self.assertEqual(len(lines), 2, lines)
        every = ["It rose to 25%.", "It rose to 25 per cent.", "It rose to 25 percent."]
        self.assertEqual(self.lines_for("rewrite", every), [])
        self.assertEqual(len(self.lines_for("fill_blank", ["25 percent"])), 2)
        self.assertEqual(self.lines_for("rewrite", ["The percentage rose."]), [])
        self.assertEqual(self.lines_for("choose_answer", ["25%"]), [])

    def graded_lines(self, position, **changes):
        def mutate(lesson):
            lesson["exercises"][position].update(changes)

        self.folder.lesson.write_text(self.original, encoding="utf-8")
        self.folder.change(mutate)
        name = f"GR-1-01-E{position + 1:02d}"
        return [line for line in rule_lines(self.folder) if name in line]

    def test_f08_r02_a_contracted_distractor_is_not_wrong(self):
        def lines(distractor):
            return self.graded_lines(
                0, accepted=["does not"], distractors=[distractor],
                options=["does not", distractor],
            )

        self.assertEqual(len(lines("doesn't")), 1)
        self.assertEqual(len(lines("Doesn\u2019t")), 1)
        self.assertEqual(lines("do not"), [])

    def test_f08_r02_a_fix_error_text_the_grader_accepts_is_refused(self):
        def lines(text, accepted):
            return self.graded_lines(2, text=text, accepted=[accepted])

        self.assertEqual(len(lines("It's big.", "It is big.")), 1)
        self.assertEqual(len(lines("We can not go.", "We cannot go.")), 1)
        self.assertEqual(len(lines("Yes, they're, here.", "Yes, they are, here.")), 1)
        self.assertEqual(len(lines("We met at 8 a.m.", "We met at 8 am.")), 1)
        self.assertEqual(lines("It are big.", "It is big."), [])


class CommaPieceTest(Lessons):
    def setUp(self):
        super().setUp()
        self.original = self.folder.lesson.read_text(encoding="utf-8")

    def reorder_lines(self, pieces, accepted):
        def mutate(lesson):
            lesson["exercises"][1].update(pieces=pieces, accepted=accepted)

        self.folder.lesson.write_text(self.original, encoding="utf-8")
        self.folder.change(mutate)
        return [line for line in rule_lines(self.folder) if "GR-1-01-E02" in line]

    def test_f08_r08_comma_pieces_build_every_accepted_answer(self):
        pieces = ["my sister,", "who is a nurse,", "lives in Hue"]
        good = "My sister, who is a nurse, lives in Hue."
        self.assertEqual(self.reorder_lines(pieces, [good]), [])
        bare = "My sister who is a nurse lives in Hue."
        self.assertEqual(len(self.reorder_lines(pieces, [good, bare])), 1)
        self.assertTrue(self.reorder_lines(pieces, ["My sister, who is a nurse, lives."]))
        self.assertEqual(
            self.reorder_lines(["at night", "I", "read"], ["At night, I read."]),
            [
                "topics/GR-1-01.json: GR-1-01-E02: "
                "the comma-free form of 'At night, I read.' is not accepted"
            ],
        )


if __name__ == "__main__":
    unittest.main()
