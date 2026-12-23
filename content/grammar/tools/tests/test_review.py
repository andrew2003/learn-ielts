import unittest

import render
import review

from tests import support


class FolderTest(unittest.TestCase):
    def setUp(self):
        self.folder = support.Folder(self)

    def test_f08_r02_review_folder_has_no_answer_key(self):
        planted = [
            {"id": "P01", "file": "GR-1-01.json", "where": "rule", "field": "en",
             "old": "Rule", "new": "Rale"}
        ]
        path = self.folder.base / "planted.json"
        support.write_json(path, planted)
        reviewed = self.folder.empty_dir("review")
        review.build_folder(
            self.folder.root, reviewed, ["GR-1-01"], planted_path=path, changed=True
        )
        self.assertEqual(
            sorted(item.name for item in reviewed.iterdir()),
            ["GR-1-01.json", "changed.json", "review-rubric.md"],
        )
        self.assertEqual(support.load_json(reviewed / "GR-1-01.json")["rule"]["en"], "Rale")
        self.assertEqual(support.load_json(self.folder.lesson)["rule"]["en"], "Rule")

    def test_f08_r02_review_folder_must_start_empty(self):
        reviewed = self.folder.empty_dir("review")
        (reviewed / "planted.json").write_text("[]", encoding="utf-8")
        with self.assertRaises(review.ReviewError):
            review.build_folder(self.folder.root, reviewed, ["GR-1-01"])


class PlantTest(unittest.TestCase):
    def test_f08_r02_planted_change_is_applied_once(self):
        lesson = support.lesson()
        entry = {"id": "P", "where": "rule", "field": "en", "old": "u", "new": "a"}
        review.apply(lesson, entry)
        self.assertEqual(lesson["rule"]["en"], "Rale")
        for old in ("zzz", "("):
            with self.assertRaises(review.ReviewError):
                review.apply(lesson, {**entry, "field": "vi", "old": old * 2, "new": "a"})

        entry = {"id": "P", "where": "GR-1-01-E01", "field": "distractors"}
        review.apply(lesson, {**entry, "old": "are", "new": "was"})
        self.assertEqual(lesson["exercises"][0]["distractors"], ["was"])
        self.assertEqual(lesson["exercises"][0]["options"], ["was", "is"])

        lesson["exercises"][4]["accepted"] = ["is", "was"]
        entry = {"id": "P", "where": "GR-1-01-E05", "field": "accepted"}
        review.apply(lesson, {**entry, "old": "was", "new": None})
        self.assertEqual(lesson["exercises"][4]["accepted"], ["is"])

        entry = {"id": "P", "where": "sources", "field": "0.url"}
        review.apply(lesson, {**entry, "old": "/a", "new": "/b"})
        self.assertEqual(lesson["sources"][0]["url"], "https://example.org/b")


class ScoreTest(unittest.TestCase):
    def test_f08_r02_score_matches_hand_counts(self):
        planted = [
            {"id": "P01", "file": "GR-1-01.json", "where": "rule"},
            {"id": "P02", "file": "GR-1-01.json", "where": "GR-1-01-E02"},
            {"id": "P03", "file": "GR-1-02.json", "where": "title"},
            {"id": "P04", "file": "GR-1-02.json", "where": "sources"},
        ]
        findings = [
            {"file": "GR-1-01.json", "where": "rule"},
            {"file": "GR-1-02.json", "where": "title"},
            {"file": "GR-1-02.json", "where": "use_task"},
        ]
        caught, missed = review.score(planted, findings)
        self.assertEqual((caught, missed), (["P01", "P03"], ["P02", "P04"]))


class RealFilesTest(unittest.TestCase):
    def test_f08_r12_rubric_lists_every_error_code(self):
        rubric = (support.GRAMMAR / "review-rubric.md").read_text(encoding="utf-8")
        codes = support.load_json(support.GRAMMAR / "error-codes.json")
        self.assertEqual(len(codes), 41)
        for item in codes:
            self.assertIn(f"`{item['code']}`", rubric)

    def test_f08_r02_render_shows_every_exercise(self):
        codes = ["GR-1-02", "GR-1-05"]
        page = render.render(codes)
        self.assertIn("AI soạn, đã kiểm tự động", page)
        for code in codes:
            lesson = support.load_json(support.GRAMMAR / "topics" / f"{code}.json")
            for item in lesson["exercises"]:
                section = page.split(f"**{item['id']}**", 1)[1].split("\n**GR-", 1)[0]
                for answer in item["accepted"]:
                    self.assertIn(answer, section, item["id"])
