import contextlib
import io
import unittest

import check_content
import review

from tests import support


def run(folder):
    output = io.StringIO()
    with contextlib.redirect_stdout(output):
        status = check_content.main([str(folder)])
    return status, output.getvalue()


class RecordedLesson(unittest.TestCase):
    def setUp(self):
        self.folder = support.Folder(self)
        self.review("first", self.folder.result())

    def review(self, name, result, changed=False):
        reviewed = self.folder.empty_dir(name)
        review.build_folder(self.folder.root, reviewed, ["GR-1-01"], changed=changed)
        review.record(self.folder.root, reviewed, result)

    def assert_refused(self, *parts):
        status, output = run(self.folder.root)
        self.assertEqual(status, 1, output)
        self.assertTrue(
            any(all(part in line for part in parts) for line in output.splitlines()), output
        )


class AfterReviewTest(RecordedLesson):
    def test_f08_r12_a_recorded_lesson_is_clean(self):
        self.assertEqual(run(self.folder.root), (0, ""))

    def test_f08_r12_an_edit_after_review_is_refused(self):
        def answer(lesson):
            lesson["exercises"][4]["accepted"] = ["was"]

        def rule(lesson):
            lesson["rule"]["vi"] = "Other"

        def added(lesson):
            lesson["exercises"].append(support.exercise(13))

        cases = {"GR-1-01-E05": answer, "rule": rule, "GR-1-01-E13": added}
        original = self.folder.lesson.read_text(encoding="utf-8")
        for part, mutate in cases.items():
            with self.subTest(part):
                self.folder.lesson.write_text(original, encoding="utf-8")
                self.folder.change(mutate)
                self.assert_refused("topics/GR-1-01.json", part)

    def test_f08_r12_a_removed_part_is_refused(self):
        self.folder.change(lambda lesson: lesson["exercises"].pop())
        self.assert_refused("GR-1-01", "GR-1-01-E12")


class RecordTest(RecordedLesson):
    def test_f08_r12_every_lesson_needs_a_record(self):
        saved = support.load_json(self.folder.record)
        self.folder.record.unlink()
        self.assert_refused("GR-1-01-v1.json")
        support.write_json(self.folder.record, {**saved, "version": 2})
        self.assert_refused("GR-1-01-v1.json", "version")

    def test_f08_r12_record_takes_hashes_from_the_reviewed_copies(self):
        reviewed = self.folder.empty_dir("second")
        review.build_folder(self.folder.root, reviewed, ["GR-1-01"])
        self.folder.change(lambda lesson: lesson["rule"].update(en="Changed"))
        review.record(self.folder.root, reviewed, self.folder.result())
        self.assert_refused("topics/GR-1-01.json", "rule")

    def test_f08_r12_changed_lists_only_the_parts_that_differ(self):
        before = support.load_json(self.folder.record)["parts"]
        self.folder.change(lambda lesson: lesson["exercises"][4].update(accepted=["was"]))
        reviewed = self.folder.empty_dir("second")
        review.build_folder(self.folder.root, reviewed, ["GR-1-01"], changed=True)
        self.assertEqual(
            support.load_json(reviewed / "changed.json"), {"GR-1-01.json": ["GR-1-01-E05"]}
        )
        self.folder.change(lambda lesson: lesson["rule"].update(en="Not reviewed"))
        review.record(self.folder.root, reviewed, self.folder.result(orders={}))
        record = support.load_json(self.folder.record)
        self.assertEqual(
            [name for name in before if record["parts"][name] != before[name]], ["GR-1-01-E05"]
        )
        self.assertEqual(record["passes"], 2)
        self.assertEqual(record["reorder_orders"], {"GR-1-01-E02": ["She is at home."]})

    def test_f08_r12_a_changed_reorder_loses_its_old_orders(self):
        self.folder.change(
            lambda lesson: lesson["exercises"][1].update(accepted=["At home she is."])
        )
        reviewed = self.folder.empty_dir("second")
        review.build_folder(self.folder.root, reviewed, ["GR-1-01"], changed=True)
        review.record(self.folder.root, reviewed, self.folder.result(orders={}))
        self.assertEqual(support.load_json(self.folder.record)["reorder_orders"], {})
        self.assert_refused("GR-1-01-v1.json", "GR-1-01-E02")

    def test_f08_r12_record_holds_what_the_folder_says(self):
        record = support.load_json(self.folder.record)
        self.assertEqual(
            {key: record[key] for key in ("code", "version", "writer", "reviewer", "rubric")},
            {"code": "GR-1-01", "version": 1, "writer": "AI",
             "reviewer": "a different AI model", "rubric": 3},
        )
        self.assertRegex(record["reviewed_at"], r"^\d{4}-\d{2}-\d{2}$")

    def test_f08_r12_a_finding_needs_an_outcome(self):
        finding = {"file": "GR-1-01.json", "where": "rule", "criterion": 1, "problem": "p"}
        for extra in ({}, {"outcome": "rejected"}, {"outcome": "rejected", "reason": " "}):
            with self.subTest(extra=extra):
                before = self.folder.record.read_text(encoding="utf-8")
                reviewed = self.folder.empty_dir(f"pass{len(extra)}{extra.get('reason')}")
                review.build_folder(self.folder.root, reviewed, ["GR-1-01"])
                with self.assertRaises(review.ReviewError):
                    review.record(
                        self.folder.root, reviewed, self.folder.result([{**finding, **extra}])
                    )
                self.assertEqual(self.folder.record.read_text(encoding="utf-8"), before)
        saved = support.load_json(self.folder.record)
        support.write_json(self.folder.record, {**saved, "findings": [finding]})
        self.assert_refused("GR-1-01-v1.json", "outcome")
        support.write_json(
            self.folder.record, {**saved, "findings": [{**finding, "outcome": "rejected"}]}
        )
        self.assert_refused("GR-1-01-v1.json", "reason")


class ReorderTest(RecordedLesson):
    def set_orders(self, orders):
        record = support.load_json(self.folder.record)
        record["reorder_orders"] = orders
        support.write_json(self.folder.record, record)

    def test_f08_r02_listed_reorder_orders_must_be_accepted(self):
        self.set_orders({"GR-1-01-E02": ["At home she is."]})
        self.assert_refused("GR-1-01-v1.json", "GR-1-01-E02")
        self.set_orders(
            {"GR-1-01-E02": [{"order": "At home she is.", "not_accepted_reason": "poetic"}]}
        )
        self.assertEqual(run(self.folder.root), (0, ""))
        self.set_orders({"GR-1-01-E02": []})
        self.assert_refused("GR-1-01-v1.json", "GR-1-01-E02")
        self.set_orders({})
        self.assert_refused("GR-1-01-v1.json", "GR-1-01-E02")


class ContentRuleTest(RecordedLesson):
    def assert_broken(self, mutate, *parts):
        original = self.folder.lesson.read_text(encoding="utf-8")
        record = self.folder.record.read_text(encoding="utf-8")
        self.folder.change(mutate)
        self.review(f"r{len(list(self.folder.base.iterdir()))}", self.folder.result())
        self.assert_refused(*parts)
        self.folder.lesson.write_text(original, encoding="utf-8")
        self.folder.record.write_text(record, encoding="utf-8")

    def test_f08_r02_content_rules(self):
        topic_map = support.load_json(self.folder.root / "topic-map.json")
        topic_map["topics"].pop()
        support.write_json(self.folder.root / "topic-map.json", topic_map)
        self.assert_refused("topic-map.json", "60")
        support.write_json(self.folder.root / "topic-map.json", support.topic_map())

        exercises = "exercises"
        self.assert_broken(
            lambda lesson: lesson[exercises][4].update(error_code="TEN-01"),
            "GR-1-01-E05", "TEN-01",
        )
        self.assert_broken(
            lambda lesson: lesson[exercises][1].update(error_code="SVA-02"),
            "GR-1-01-E02", "WOR-",
        )
        self.assert_broken(
            lambda lesson: lesson[exercises].pop(1), "GR-1-01.json", "reorder"
        )
        self.assert_broken(
            lambda lesson: lesson[exercises][1]["accepted"].append("At home, she is."),
            "GR-1-01-E02", "comma",
        )
        self.assert_broken(
            lambda lesson: lesson[exercises][2].update(kind="rewrite"),
            "GR-1-01.json", "fix_error",
        )

    def test_f08_r02_wrong_usage(self):
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(check_content.main([]), 2)
            self.assertEqual(check_content.main([str(self.folder.base / "nowhere")]), 2)

    def test_f08_r02_broken_json_is_one_line(self):
        self.folder.lesson.write_text("{", encoding="utf-8")
        status, output = run(self.folder.root)
        self.assertEqual(status, 1)
        self.assertIn("topics/GR-1-01.json", output)


class RealFolderTest(unittest.TestCase):
    def test_f08_r04_the_real_folder_passes(self):
        self.assertEqual(run(support.GRAMMAR), (0, ""))
