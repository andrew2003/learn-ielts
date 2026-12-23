"""Level-4 exercises whose instruction has to rule out other good answers."""

import unittest

from tests import support

# Without these words a correct English answer to the exercise would be marked wrong.
LIMITS = {
    "GR-4-01-E09": ("“sharp”", "“sharp”"),
    "GR-4-01-E12": ("“dramatic”", "“dramatic”"),
    "GR-4-04-E11": ("“rise”", "“rise”"),
    "GR-4-04-E12": ("“fall”", "“fall”"),
    "GR-4-05-E10": ("“press”", "“press”"),
    "GR-4-08-E01": ("careful", "thận trọng"),
    "GR-4-08-E02": ("careful", "thận trọng"),
    "GR-4-08-E04": ("“lik”", "“lik”"),
    "GR-4-09-E01": ("formal", "trang trọng"),
    "GR-4-09-E02": ("formal", "trang trọng"),
    "GR-4-09-E03": ("formal", "trang trọng"),
    "GR-4-11-E09": ("“finish”", "“finish”"),
    "GR-4-12-E09": ("“grow”", "“grow”"),
    "GR-4-12-E10": ("“decrease”", "“decrease”"),
    "GR-4-12-E11": ("“reduce”", "“reduce”"),
    "GR-4-12-E12": ("“discover”", "“discover”"),
    "GR-4-12-E13": ("ends with “problems”", "kết thúc bằng “problems”"),
    "GR-4-12-E16": ("ends with “illness”", "kết thúc bằng “illness”"),
    "GR-4-14-E04": ("present form", "hiện tại"),
    "GR-4-14-E13": ("ends with “met”", "kết thúc bằng “met”"),
    "GR-4-14-E14": ("ends with “cost”", "kết thúc bằng “cost”"),
}


def instructions():
    found = {}
    for path in (support.GRAMMAR / "topics").glob("GR-4-*.json"):
        for item in support.load_json(path)["exercises"]:
            found[item["id"]] = item["instruction"]
    return found


class Level4AnswersTest(unittest.TestCase):
    def test_f08_r02_level_4_instructions_rule_out_other_good_answers(self):
        found = instructions()
        for code, (english, vietnamese) in LIMITS.items():
            with self.subTest(code=code):
                self.assertIn(english, found[code]["en"])
                self.assertIn(vietnamese, found[code]["vi"])
