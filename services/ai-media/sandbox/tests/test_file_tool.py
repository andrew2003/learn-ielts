"""Tests of the pure parts of file_tool.py. Run:
python3 -I -m unittest discover -s services/ai-media/sandbox/tests -t services/ai-media/sandbox
"""

import json
import os
import struct
import unittest
import zlib

import file_tool as tool


class BandTokens(unittest.TestCase):
    def test_f01_r16_keeps_whole_tokens_of_one_to_four_digits(self):
        text = "10\n 8 \n007\n12345\nab1\n0\n"
        self.assertEqual(tool.band_tokens(text), ["10", "8"])

    def test_f01_r16_distinct_in_order_of_appearance(self):
        self.assertEqual(tool.band_tokens("9\n10\n9\n"), ["9", "10"])

    def test_f01_r16_empty_text_has_no_token(self):
        self.assertEqual(tool.band_tokens(""), [])


class PdfInfo(unittest.TestCase):
    def test_reads_pages_and_encryption(self):
        info = tool.parse_info("Title: x\nEncrypted:      no\nPages:          3\n")
        self.assertEqual(info, (3, False))
        info = tool.parse_info("Encrypted:      yes (print:yes)\nPages:          2\n")
        self.assertEqual(info, (2, True))

    def test_missing_page_count_is_none(self):
        self.assertEqual(tool.parse_info("Title: x\n"), (None, False))

    def test_page_sizes_and_rotation(self):
        text = (
            "Page    1 size: 595.28 x 841.89 pts (A4)\n"
            "Page    1 rot:  90\n"
            "Page    2 size: 200 x 300 pts\n"
            "Page    2 rot:  0\n"
        )
        sizes, rotations = tool.parse_pages(text)
        self.assertEqual(sizes, {1: (595.28, 841.89), 2: (200.0, 300.0)})
        self.assertEqual(rotations, {1: 90, 2: 0})


class QrBoxes(unittest.TestCase):
    def test_f01_r16_the_box_is_made_of_the_corner_points_only(self):
        points = [(100, 200), (100, 300), (220, 300), (220, 200)]
        self.assertEqual(tool.bounding_box(points), (100, 200, 220, 300))

    def test_f01_r16_no_corner_gives_no_box(self):
        self.assertIsNone(tool.bounding_box([]))

    def test_f01_r16_the_tool_never_asks_for_the_payload(self):
        with open(tool.__file__, encoding="utf-8") as handle:
            source = handle.read()
        self.assertNotIn("zbar_symbol_get_data", source)
        self.assertNotIn("--xml", source)

    def test_boxes_are_padded_and_clipped(self):
        self.assertEqual(tool.pad_box((100, 200, 220, 300), 8, 1000, 1000), (92, 192, 228, 308))
        self.assertEqual(tool.pad_box((3, 2, 990, 995), 8, 1000, 1000), (0, 0, 998, 1000))

    def test_permille_rounds_outwards(self):
        x, y, w, h = tool.permille((92, 192, 228, 308), 1240, 1754)
        self.assertLessEqual(x * 1240 / 1000, 92)
        self.assertLessEqual(y * 1754 / 1000, 192)
        self.assertGreaterEqual((x + w) * 1240 / 1000, 228)
        self.assertGreaterEqual((y + h) * 1754 / 1000, 308)


class Png(unittest.TestCase):
    def test_f01_r16_png_round_trip_with_a_white_box(self):
        width, height = 6, 4
        pixels = bytearray(b"\x10\x20\x30" * (width * height))
        tool.paint_white(pixels, width, height, (1, 1, 4, 3))
        png = tool.encode_png(width, height, bytes(pixels))
        self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
        raw = b""
        position = 8
        while position < len(png):
            (length,) = struct.unpack(">I", png[position : position + 4])
            kind = png[position + 4 : position + 8]
            data = png[position + 8 : position + 8 + length]
            if kind == b"IDAT":
                raw += data
            position += 12 + length
        rows = zlib.decompress(raw)
        stride = width * 3
        self.assertEqual(len(rows), height * (stride + 1))
        decoded = []
        for y in range(height):
            row = rows[y * (stride + 1) : (y + 1) * (stride + 1)]
            self.assertEqual(row[0], 0)
            decoded.append(row[1:])
        self.assertEqual(decoded[0][:3], b"\x10\x20\x30")
        self.assertEqual(decoded[1][3:6], b"\xff\xff\xff")
        self.assertEqual(decoded[2][9:12], b"\xff\xff\xff")
        self.assertEqual(decoded[2][12:15], b"\x10\x20\x30")
        self.assertEqual(decoded[3][3:6], b"\x10\x20\x30")

    def test_f01_r16_a_gray_png_has_one_channel(self):
        png = tool.encode_png(2, 2, bytes([0, 255, 255, 0]), 1)
        header = png[16:29]
        self.assertEqual(struct.unpack(">IIBB", header[:10]), (2, 2, 8, 0))

    def test_ppm_header_is_read(self):
        data = b"P6\n2 1\n255\n" + bytes(range(6))
        self.assertEqual(tool.read_ppm(data), (2, 1, bytes(range(6))))

    def test_a_gray_image_is_read(self):
        data = b"P5\n3 2\n255\n" + bytes(range(6))
        self.assertEqual(tool.read_pgm(data), (3, 2, bytes(range(6))))

    def test_a_bad_ppm_is_refused(self):
        with self.assertRaises(tool.ToolError):
            tool.read_ppm(b"P5\n2 1\n255\nxx")
        with self.assertRaises(tool.ToolError):
            tool.read_ppm(b"P6\n2 1\n255\nxx")


class JpegSize(unittest.TestCase):
    def test_reads_the_frame_header(self):
        jpeg = (
            b"\xff\xd8"
            + b"\xff\xe0\x00\x04ab"
            + b"\xff\xc0\x00\x11\x08\x06\x40\x04\xd8\x03"
            + b"\x00" * 9
        )
        self.assertEqual(tool.jpeg_size(jpeg), (1240, 1600))

    def test_not_a_jpeg_is_refused(self):
        with self.assertRaises(tool.ToolError):
            tool.jpeg_size(b"GIF89a")


class Deadline(unittest.TestCase):
    def test_a_spent_deadline_raises_the_timeout_code(self):
        deadline = tool.Deadline(0)
        with self.assertRaises(tool.ToolError) as caught:
            deadline.remaining()
        self.assertEqual(caught.exception.exit_code, tool.EXIT_TIMEOUT)
        self.assertEqual(caught.exception.code, "FILE_TIMEOUT")

    def test_time_left_is_positive_and_small(self):
        left = tool.Deadline(5).remaining()
        self.assertTrue(0 < left <= 5)


class TextLayer(unittest.TestCase):
    def test_f01_r25_a_page_needs_twenty_characters_that_are_not_spaces(self):
        self.assertTrue(tool.has_text_layer("a" * 20))
        self.assertFalse(tool.has_text_layer("a" * 19 + " \n\t "))
        self.assertFalse(tool.has_text_layer(""))

    def test_f01_r25_text_is_cut_at_a_character_boundary(self):
        text = "\u00e9" * (tool.MAX_TEXT_BYTES // 2 + 10)
        data = tool.clip_text(text)
        self.assertLessEqual(len(data), tool.MAX_TEXT_BYTES)
        data.decode("utf-8")
        self.assertEqual(tool.clip_text("short\x00 text"), b"short text")


class Osd(unittest.TestCase):
    def test_f13_r09_reads_rotation_and_confidence(self):
        text = "Page number: 0\nOrientation in degrees: 270\nRotate: 90\nOrientation confidence: 12.40\n"
        self.assertEqual(tool.parse_osd(text), (90, 12.4))

    def test_f13_r09_missing_or_odd_answers_are_none(self):
        self.assertIsNone(tool.parse_osd(""))
        self.assertIsNone(tool.parse_osd("Rotate: 90\n"))
        self.assertIsNone(tool.parse_osd("Rotate: 45\nOrientation confidence: 9.0\n"))


try:
    from PIL import Image
except ImportError:  # the sandbox image has Pillow; a bare machine may not
    Image = None


@unittest.skipIf(Image is None, "Pillow is not installed")
class Photo(unittest.TestCase):
    def setUp(self):
        import tempfile

        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.out = os.path.join(self.directory.name, "out")
        os.mkdir(self.out)

    def options(self, name):
        class Options:
            pass

        options = Options()
        options.image = os.path.join(self.directory.name, name)
        options.out = self.out
        options.max_image_bytes = 5 * 1048576
        options.deadline_secs = 30
        return options

    def make(self, name, size=(900, 700), fmt="PNG", orientation=None, mode="RGB"):
        image = Image.new(mode, size, (240, 240, 240) if mode == "RGB" else (240, 240, 240, 255))
        for x in range(0, size[0], 7):
            image.putpixel((x, size[1] // 2), (0, 0, 0) if mode == "RGB" else (0, 0, 0, 255))
        extra = {}
        if orientation is not None:
            exif = Image.Exif()
            exif[0x0112] = orientation
            extra["exif"] = exif.tobytes()
        image.save(os.path.join(self.directory.name, name), fmt, **extra)
        return self.options(name)

    def result(self):
        with open(os.path.join(self.out, "result.json"), encoding="utf-8") as handle:
            return json.load(handle)

    def test_f13_r09_exif_orientation_six_turns_the_photo_ninety_degrees(self):
        options = self.make("a.jpg", fmt="JPEG", orientation=6)
        tool.split_image(options, osd=lambda *_: self.fail("no OSD when EXIF says"))
        page = self.result()["pages"][0]
        self.assertEqual((page["rotation"], page["rotation_unsure"]), (90, False))
        self.assertEqual(self.result()["pages_total"], 1)
        self.assertFalse(page["has_text"])
        with Image.open(os.path.join(self.out, "p001.jpg")) as made:
            self.assertEqual((made.format, made.size), ("JPEG", (700, 900)))

    def test_f13_r09_without_exif_a_sure_osd_turns_the_photo(self):
        options = self.make("b.png")
        tool.split_image(options, osd=lambda *_: 180)
        page = self.result()["pages"][0]
        self.assertEqual((page["rotation"], page["rotation_unsure"]), (180, False))

    def test_f13_r09_osd_unsure_keeps_the_photo_and_says_so(self):
        options = self.make("c.png")
        tool.split_image(options, osd=lambda *_: None)
        page = self.result()["pages"][0]
        self.assertEqual((page["rotation"], page["rotation_unsure"]), (0, True))
        with Image.open(os.path.join(self.out, "p001.jpg")) as made:
            self.assertEqual(made.size, (900, 700))

    def test_f01_r02_png_with_alpha_and_webp_are_read(self):
        tool.split_image(self.make("d.png", mode="RGBA"), osd=lambda *_: None)
        tool.split_image(self.make("e.webp", fmt="WEBP"), osd=lambda *_: None)

    def test_f01_r02_a_small_photo_is_unreadable(self):
        for size in ((599, 900), (900, 599)):
            options = self.make("f.png", size=size)
            with self.assertRaises(tool.ToolError) as caught:
                tool.split_image(options, osd=lambda *_: None)
            self.assertEqual(
                (caught.exception.code, caught.exception.exit_code), ("IMAGE_UNREADABLE", 13)
            )

    def test_f01_r02_bytes_that_are_not_an_image_are_unreadable(self):
        path = os.path.join(self.directory.name, "g.png")
        with open(path, "wb") as handle:
            handle.write(b"\x89PNG\r\n\x1a\nnot really")
        with self.assertRaises(tool.ToolError) as caught:
            tool.split_image(self.options("g.png"), osd=lambda *_: None)
        self.assertEqual(caught.exception.code, "IMAGE_UNREADABLE")

    def test_f01_r02_a_picture_over_the_byte_limit_is_made_smaller(self):
        import random

        random.seed(1)
        image = Image.frombytes("RGB", (1600, 1200), bytes(random.getrandbits(8) for _ in range(1600 * 1200 * 3)))
        image.save(os.path.join(self.directory.name, "h.png"), "PNG")
        options = self.options("h.png")
        options.max_image_bytes = 300_000
        tool.split_image(options, osd=lambda *_: None)
        self.assertLessEqual(os.path.getsize(os.path.join(self.out, "p001.jpg")), 300_000)


if __name__ == "__main__":
    unittest.main()
