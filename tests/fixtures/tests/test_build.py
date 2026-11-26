import hashlib
import json
import re
import shutil
import subprocess
import sys
import unittest
import wave
from array import array
from pathlib import Path

from fixture_tools import build, scan
from tests.common import FIXTURE, ROOT, SOURCES, built, copy_fixture, load, save, temp_dir

SCRIPT = ROOT / "build_fixtures.py"


def run(*args):
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args], capture_output=True, text=True, timeout=300, check=False
    )


def hashes(folder):
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(Path(folder).iterdir()) if p.is_file()}


def read_wav(path):
    with wave.open(str(path), "rb") as handle:
        params = handle.getparams()
        samples = array("h")
        samples.frombytes(handle.readframes(params.nframes))
    return params, samples


class AudioTests(unittest.TestCase):
    def test_f01_r15_audio_files_are_valid_wav(self):
        out = built().out_dir
        timing = json.loads((out / "timing.json").read_text())
        for part in timing["parts"]:
            path = out / f"t1_audio{part['part']}.wav"
            params, _ = read_wav(path)
            self.assertEqual((params.nchannels, params.sampwidth, params.framerate), (1, 2, 16000))
            self.assertLess(path.stat().st_size, 6 * 1024 * 1024)
            header_ms = params.nframes * 1000 // params.framerate
            self.assertLessEqual(abs(header_ms - part["duration_ms"]), 20)
        self.assertEqual(len(timing["parts"]), 4)

    def test_f01_r15_audio_timing_matches_sentences(self):
        out = built().out_dir
        timing = json.loads((out / "timing.json").read_text())
        for part in timing["parts"]:
            _, samples = read_wav(out / part["audio_file"])
            evidence = {s["id"] for s in load("transcripts.json")["parts"][part["part"] - 1]["sentences"] if s["underlined"]}
            previous_end = 1000 - 400
            beeps = 0
            for sentence in part["sentences"]:
                self.assertGreaterEqual(sentence["start_ms"], previous_end + 400)
                self.assertGreater(sentence["end_ms"], sentence["start_ms"])
                previous_end = sentence["end_ms"]
                gap_mid = (sentence["end_ms"] + 200) * 16
                self.assertLess(max(abs(v) for v in samples[gap_mid - 80 : gap_mid + 80]), 50)
                voice_mid = (sentence["start_ms"] + 700) * 16
                self.assertGreater(max(abs(v) for v in samples[voice_mid - 800 : voice_mid + 800]), 1000)
                if sentence["id"] in evidence:
                    beeps += 1
                    mid = (sentence["start_ms"] + 175) * 16
                    self.assertGreater(max(abs(v) for v in samples[mid - 80 : mid + 80]), 9000)
                else:
                    mid = (sentence["start_ms"] + 175) * 16
                    self.assertLess(max(abs(v) for v in samples[mid - 80 : mid + 80]), 9000)
            self.assertGreater(beeps, 0)
            self.assertLessEqual(previous_end + 400, part["duration_ms"])
        for question in timing["questions"]:
            part = timing["parts"][question["part"] - 1]
            self.assertTrue(0 <= question["evidence_start_ms"] < question["evidence_end_ms"] <= part["duration_ms"])
        self.assertEqual([q["number"] for q in timing["questions"]], list(range(1, 41)))

    def test_f01_r15_build_is_deterministic(self):
        first = built().out_dir
        second = temp_dir() / "again"
        build.build_all(FIXTURE, second)
        self.assertEqual(hashes(first), hashes(second))
        self.assertEqual(len(hashes(first)), 7)


def pdf_text_without_streams(data):
    return re.sub(rb"stream\r?\n.*?endstream", b"", data, flags=re.S)


class PdfTests(unittest.TestCase):
    def test_f01_r16_scan_pdf_is_valid_and_has_no_text(self):
        out = built().out_dir
        path = out / "ai-test-1-scan.pdf"
        data = path.read_bytes()
        self.assertTrue(data.startswith(b"%PDF-"))
        self.assertLess(len(data), 12 * 1024 * 1024)
        start = int(re.search(rb"startxref\n(\d+)\n%%EOF\n$", data).group(1))
        self.assertTrue(data[start:].startswith(b"xref\n"))
        entries = re.findall(rb"(\d{10}) 00000 n \n", data[start:])
        self.assertGreater(len(entries), 0)
        for number, offset in enumerate(entries, start=1):
            self.assertTrue(data[int(offset) :].startswith(f"{number} 0 obj\n".encode()), number)
        pages = len(re.findall(rb"/Type /Page /", data))
        self.assertTrue(10 <= pages <= 24, pages)
        structure = pdf_text_without_streams(data)
        self.assertNotIn(b"/Font", structure)
        self.assertNotIn(b"BT", structure)
        if shutil.which("pdftoppm") is None:
            self.skipTest("pdftoppm is not installed: the page conversion check was skipped")
        result = subprocess.run(
            ["pdftoppm", "-r", "30", "-png", "-f", "1", "-l", "1", str(path), str(temp_dir() / "pg")],
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_f01_r16_pages_json_maps_printed_numbers(self):
        pages = json.loads((built().out_dir / "scan_pages.json").read_text())["pages"]
        self.assertEqual([p["pdf_page"] for p in pages], list(range(1, len(pages) + 1)))
        kinds = [p["kind"] for p in pages]
        self.assertEqual(kinds[0], "cover")
        self.assertEqual(kinds.count("cover"), 1)
        self.assertEqual(kinds.count("insert"), 1)
        insert_index = kinds.index("insert")
        self.assertTrue(0 < insert_index < kinds.index("answers"))
        printed = [p["printed_number"] for p in pages if p["kind"] not in ("cover", "insert")]
        self.assertEqual(printed, list(range(3, 3 + len(printed))))
        for page in pages:
            if page["kind"] in ("cover", "insert"):
                self.assertIsNone(page["printed_number"])
        for page in pages[:insert_index]:
            if page["printed_number"] is not None:
                self.assertNotEqual(page["pdf_page"], page["printed_number"])
        self.assertEqual(pages[1]["printed_number"], 3)
        for number in range(1, 41):
            on = {k: [p for p in pages if p["kind"] == k and number in p["questions"]] for k in ("questions", "answers", "transcript")}
            self.assertEqual(len(on["questions"]), 1, number)
            self.assertGreaterEqual(len(on["answers"]), 1, number)
            self.assertGreaterEqual(len(on["transcript"]), 1, number)
        for page in pages:
            self.assertIn(page["quality"], ("normal", "faded"))

    def test_f01_r16_insert_page_has_no_real_link(self):
        result = built()
        inserts = [p for p in result.pages if p.kind == "insert"]
        self.assertEqual(len(inserts), 1)
        self.assertIn("Scan for more practice (not a real link)", inserts[0].text())
        for name in SOURCES:
            text = (FIXTURE / name).read_text().lower()
            self.assertNotIn("http", text)
            self.assertNotIn("www.", text)
        for page in result.pages:
            self.assertNotIn("http", page.text().lower())
            self.assertNotIn("www.", page.text().lower())

    def test_f01_r16_one_faded_page(self):
        pages = built().pages
        faded = [p for p in pages if p.quality == "faded"]
        self.assertEqual(len(faded), 1)
        self.assertEqual(faded[0].kind, "transcript")
        faded_level = scan.ink_darkness(faded[0].pixels)
        for page in pages:
            if page is not faded[0]:
                self.assertGreater(scan.ink_darkness(page.pixels), faded_level, page.pdf_page)
        for page in pages:
            self.assertEqual(len(page.pixels), scan.WIDTH * scan.HEIGHT)

    def test_f01_r16_the_pdf_has_no_embedded_text_layer(self):
        if shutil.which("pdftotext") is None:
            self.skipTest("pdftotext is not installed")
        out = subprocess.run(
            ["pdftotext", str(built().out_dir / "ai-test-1-scan.pdf"), "-"], capture_output=True, text=True, check=False
        )
        self.assertEqual(out.stdout.strip(), "")


class CommandLineTests(unittest.TestCase):
    def test_cli_check_ok_and_exit_codes(self):
        result = run("--check")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), "OK: 4 parts, 40 questions, label ai_generated")
        folder = copy_fixture()
        manifest = load("manifest.json", folder)
        del manifest["source_kind"]
        save(folder, "manifest.json", manifest)
        broken = run("--check", "--fixture", str(folder))
        self.assertEqual(broken.returncode, 1)
        self.assertIn("source_kind", broken.stderr)
        self.assertNotIn("Traceback", broken.stderr)
        self.assertEqual(run("--nonsense").returncode, 2)

    def test_cli_never_writes_into_sources(self):
        before = hashes(FIXTURE)
        out = temp_dir() / "cli-out"
        result = run("--out", str(out))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("ai-test-1-scan.pdf", result.stdout)
        self.assertEqual(hashes(FIXTURE), before)
        self.assertEqual(len(list(out.iterdir())), 7)
        refused = run("--out", str(FIXTURE))
        self.assertEqual(refused.returncode, 1)
        self.assertIn("refusing", refused.stderr)
        self.assertNotIn("Traceback", refused.stderr)
        self.assertEqual(hashes(FIXTURE), before)
        self.assertEqual(run("--out", str(FIXTURE / "other")).returncode, 1)
        self.assertEqual(hashes(FIXTURE), before)


if __name__ == "__main__":
    unittest.main()
