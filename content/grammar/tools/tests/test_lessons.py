"""Answers a learner can type for the real lessons must not be marked wrong."""

import re
import unittest

import check_content

from tests import support


def exercises():
    for path in sorted((support.GRAMMAR / "topics").glob("*.json")):
        yield from support.load_json(path)["exercises"]


class OtherGoodAnswersTest(unittest.TestCase):
    def test_f08_r02_other_good_orders_are_ruled_out_by_the_instruction(self):
        by_id = {item["id"]: item for item in exercises()}
        cases = [
            ("GR-1-06-E11", "From where is your teacher?", "Start with “Where”",
             "bắt đầu bằng “Where”", lambda text: text.startswith("Where")),
            ("GR-1-08-E10", "The children in the park play football.", "ends with the place",
             "kết thúc bằng nơi chốn", lambda text: text.endswith("in the park.")),
            ("GR-1-14-E13", "How do you often exercise?", "starts with “How often”",
             "bắt đầu bằng “How often”", lambda text: text.startswith("How often")),
            ("GR-2-13-E13", "Tokyo in Japan is the biggest city.", "ends with “Japan”",
             "kết thúc bằng “Japan”", lambda text: text.endswith("Japan.")),
            ("GR-2-14-E14", "We visit Hue to plan.", "ends with “Hue”",
             "kết thúc bằng “Hue”", lambda text: text.endswith("Hue.")),
            ("GR-2-14-E15", "Walking for your health is good.", "ends with “health”",
             "kết thúc bằng “health”", lambda text: text.endswith("health.")),
            ("GR-2-15-E13", "The bus had left already.", "ends with “left”",
             "kết thúc bằng “left”", lambda text: text.endswith("left.")),
            ("GR-3-07-E13", "She would have arrived on time if Lan had left earlier.",
             "starts with “If”", "bắt đầu bằng “If”", lambda text: text.startswith("If")),
            ("GR-3-07-E15", "He would have a car now if Nam had saved money.",
             "starts with “If”", "bắt đầu bằng “If”", lambda text: text.startswith("If")),
        ]
        for name, other, en, vi, allowed in cases:
            with self.subTest(name):
                item = by_id[name]
                self.assertFalse(allowed(other))
                self.assertEqual([text for text in item["accepted"] if not allowed(text)], [])
                self.assertIn(en, item["instruction"]["en"])
                self.assertIn(vi, item["instruction"]["vi"])

    def test_f08_r02_other_good_modals_are_ruled_out_by_the_instruction(self):
        by_id = {item["id"]: item for item in exercises()}
        cases = [
            ("GR-3-06-E10", "If the city had a metro, people could drive less.",
             "with “would”", "bằng “would”"),
            ("GR-3-07-E06", "If Minh had set an alarm, he might not have overslept.",
             "use “would”", "dùng “would”"),
        ]
        for name, other, en, vi in cases:
            with self.subTest(name):
                item = by_id[name]
                self.assertNotIn("would", other)
                self.assertEqual([text for text in item["accepted"] if "would" not in text], [])
                self.assertIn(en, item["instruction"]["en"])
                self.assertIn(vi, item["instruction"]["vi"])

    def test_f08_r01_the_linking_adverb_rule_finishes_its_sentences(self):
        lesson = support.load_json(support.GRAMMAR / "topics" / "GR-3-15.json")
        for language, rule in lesson["rule"].items():
            with self.subTest(language):
                self.assertNotIn("...", rule)
                self.assertIn("Moreover, it is free.", rule)

    def test_f08_r02_the_corrected_sentence_alone_is_accepted(self):
        for item in exercises():
            parts = re.split(r"(?<=[.!?])\s+", item["text"])
            if item["kind"] != "fix_error" or len(parts) != 2:
                continue
            accepted = {check_content.normalise(text) for text in item["accepted"]}
            for text in item["accepted"]:
                if text.startswith(parts[0] + " "):
                    with self.subTest(item["id"], answer=text):
                        alone = text.removeprefix(parts[0] + " ")
                        self.assertIn(check_content.normalise(alone), accepted)
