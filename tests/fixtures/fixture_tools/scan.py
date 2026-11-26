"""Draw the sample test as a fake scanned book and write it as an image-only PDF."""

import math
import random
import textwrap
import zlib
from collections import Counter

from fixture_tools import font5x7

WIDTH = 1240
HEIGHT = 1754
MEDIA_BOX = (595.28, 841.89)
SCALE = 3
CHAR_ADVANCE = 6 * SCALE
CHARS_PER_LINE = 62
MARGIN_X = (WIDTH - CHARS_PER_LINE * CHAR_ADVANCE) // 2
LINE_STEP = 36
BLOCK_GAP = 12
BODY_TOP = 130
BODY_BOTTOM = 1620
HEADER_Y = 48
FOOTER_Y = 1664
HEADER_TEXT = "AI-WRITTEN SAMPLE TEST 1"
MARGIN_NUMBER_X = 10
MARGIN_NUMBER_SCALE = 2
MAP_HEIGHT = 620
DIAGRAM_HEIGHT = 440
DRAWING_X = 124
DRAWING_WIDTH = WIDTH - 2 * DRAWING_X
FADED_PART = 3
SPECKLES = 300
MAX_SKEW_DEGREES = 0.4
NORMAL = {"paper": 232, "ink": 40}
FADED = {"paper": 215, "ink": 150}
INSERT_AFTER_PART = 2


class Page:
    def __init__(self, kind, parts=()):
        self.kind = kind
        self.parts = list(parts)
        self.questions = []
        self.ops = []
        self.quality = "normal"
        self.printed_number = None
        self.pdf_page = None
        self.pixels = None

    def text(self):
        return "\n".join(op[3] for op in self.ops if op[0] == "text")


class Canvas:
    def __init__(self, paper, ink):
        self.paper = paper
        self.ink = ink
        self.rows = [bytearray([paper]) * WIDTH for _ in range(HEIGHT)]
        self._cells = {}

    def fill(self, x, y, w, h, value=None):
        value = self.ink if value is None else value
        x0, x1 = max(0, x), min(WIDTH, x + w)
        if x1 <= x0:
            return
        chunk = bytes([value]) * (x1 - x0)
        for row in range(max(0, y), min(HEIGHT, y + h)):
            self.rows[row][x0:x1] = chunk

    def hline(self, x1, x2, y, thickness=3):
        self.fill(min(x1, x2), y - thickness // 2, abs(x2 - x1) + 1, thickness)

    def vline(self, x, y1, y2, thickness=3):
        self.fill(x - thickness // 2, min(y1, y2), thickness, abs(y2 - y1) + 1)

    def rect(self, x, y, w, h, thickness=3):
        self.hline(x, x + w, y, thickness)
        self.hline(x, x + w, y + h, thickness)
        self.vline(x, y, y + h, thickness)
        self.vline(x + w, y, y + h, thickness)

    def line(self, x1, y1, x2, y2, thickness=3):
        if x1 == x2:
            self.vline(x1, y1, y2, thickness)
        elif y1 == y2:
            self.hline(x1, x2, y1, thickness)
        else:
            steps = max(abs(x2 - x1), abs(y2 - y1))
            for i in range(steps + 1):
                px = round(x1 + (x2 - x1) * i / steps)
                py = round(y1 + (y2 - y1) * i / steps)
                self.fill(px - thickness // 2, py - thickness // 2, thickness, thickness)

    def arrow(self, x1, y1, x2, y2):
        self.line(x1, y1, x2, y2)
        angle = math.atan2(y2 - y1, x2 - x1)
        for turn in (2.6, -2.6):
            self.line(
                x2,
                y2,
                round(x2 + 18 * math.cos(angle + turn)),
                round(y2 + 18 * math.sin(angle + turn)),
                3,
            )

    def _cell_rows(self, char, scale):
        key = (char, scale)
        if key not in self._cells:
            bits = font5x7.glyph(char)
            rows = []
            for value in bits:
                cell = bytearray()
                for column in range(5):
                    on = value >> (4 - column) & 1
                    cell += bytes([self.ink if on else self.paper]) * scale
                cell += bytes([self.paper]) * scale
                rows.extend([bytes(cell)] * scale)
            self._cells[key] = rows
        return self._cells[key]

    def text(self, x, y, text, scale=SCALE):
        advance = 6 * scale
        for index, char in enumerate(text):
            left = x + index * advance
            if char == " " or left < 0 or left + advance > WIDTH:
                continue
            for offset, cell in enumerate(self._cell_rows(char, scale)):
                row = y + offset
                if 0 <= row < HEIGHT:
                    self.rows[row][left : left + advance] = cell

    def shear(self, degrees):
        slope = math.tan(math.radians(degrees))
        blank = bytes([self.paper])
        for y, row in enumerate(self.rows):
            shift = round((y - HEIGHT / 2) * slope)
            if shift > 0:
                self.rows[y] = bytearray(blank * shift) + row[: WIDTH - shift]
            elif shift < 0:
                self.rows[y] = row[-shift:] + bytearray(blank * -shift)

    def speckle(self, rng, count):
        for _ in range(count):
            self.fill(rng.randrange(WIDTH - 2), rng.randrange(HEIGHT - 2), 2, 2, rng.randint(100, 170))

    def pixels(self):
        return b"".join(self.rows)


def ink_level(pixels):
    """Most common value among clearly dark pixels: the ink grey of a page."""
    counts = Counter(pixels)
    dark = {value: count for value, count in counts.items() if value < 200}
    return max(dark, key=lambda value: dark[value])


def ink_darkness(pixels):
    return 255 - ink_level(pixels)


def centred(text, scale=SCALE):
    return (WIDTH - len(text) * 6 * scale) // 2


class Flow:
    """Places blocks of text and drawings on pages of one kind."""

    def __init__(self, kind):
        self.kind = kind
        self.pages = []
        self.cursor = BODY_BOTTOM + 1

    def _page(self, height):
        if self.cursor + height > BODY_BOTTOM:
            self.pages.append(Page(self.kind))
            self.cursor = BODY_TOP
        return self.pages[-1]

    def lines(self, lines, scale=SCALE, questions=(), part=None, underline=False, margin=None, gap=BLOCK_GAP):
        step = LINE_STEP if scale <= 3 else 8 * scale + 14
        height = len(lines) * step
        page = self._page(height)
        for number, line in enumerate(lines):
            page.ops.append(("text", MARGIN_X, self.cursor + number * step, line, scale))
        if underline and lines:
            width = max(len(line) for line in lines) * 6 * scale - 3 * scale
            y = self.cursor + (len(lines) - 1) * step + 7 * scale + 4
            page.ops.append(("line", MARGIN_X, y, MARGIN_X + width, y, False))
        if margin:
            page.ops.append(("text", MARGIN_NUMBER_X, self.cursor, margin, MARGIN_NUMBER_SCALE))
        page.questions.extend(questions)
        if part is not None and part not in page.parts:
            page.parts.append(part)
        self.cursor += height + gap

    def drawing(self, shapes, height, questions, part):
        page = self._page(height + 20)
        top = self.cursor
        for shape in shapes:
            page.ops.append(("shape", shape, DRAWING_X, top, DRAWING_WIDTH, height))
        page.questions.extend(questions)
        if part not in page.parts:
            page.parts.append(part)
        self.cursor += height + 20 + BLOCK_GAP


def wrap(text, first="", rest=""):
    lines = []
    for paragraph in text.split("\n"):
        lines.extend(
            textwrap.wrap(
                paragraph,
                width=CHARS_PER_LINE,
                initial_indent=first if not lines else rest,
                subsequent_indent=rest,
                break_long_words=True,
            )
            or [""]
        )
    return lines


def question_pages(test, part_number):
    flow = Flow("questions")
    first = 10 * (part_number - 1) + 1
    flow.lines([f"PART {part_number}"], scale=5, part=part_number, gap=4)
    flow.lines([f"Questions {first} - {first + 9}"], part=part_number)
    items = {item["number"]: item for item in test["items"]}
    for group in (g for g in test["groups"] if g["part"] == part_number):
        low, high = group["first_question"], group["last_question"]
        head = f"Questions {low} - {high}" if high > low else f"Question {low}"
        flow.lines([head] + wrap(group["instruction"]), part=part_number)
        shared = group.get("shared_text")
        if shared:
            table = group["type"] == "table_completion"
            flow.lines(wrap(shared), questions=range(low, high + 1) if table else (), part=part_number)
        if group.get("options") and group["type"] in ("matching", "multiple_choice_many", "diagram_labelling"):
            option_lines = []
            for option in group["options"]:
                option_lines += wrap(option["text"], f"  {option['letter']}  ", "     ")
            flow.lines(option_lines, part=part_number)
        if group.get("drawing"):
            height = MAP_HEIGHT if group["type"] == "map_labelling" else DIAGRAM_HEIGHT
            flow.drawing(group["drawing"], height, (), part_number)
        if group["type"] == "table_completion":
            continue
        for number in range(low, high + 1):
            item = items[number]
            lines = wrap(item["prompt"], f"{number:<4}", "    ")
            for option in item.get("options", []):
                lines += wrap(option["text"], f"    {option['letter']}  ", "         ")
            flow.lines(lines, questions=[number], part=part_number)
    return flow.pages


def answer_pages(answers):
    flow = Flow("answers")
    flow.lines(["ANSWER KEY"], scale=5, gap=8)
    for answer in answers["answers"]:
        number = answer["number"]
        note = "  (either order)" if answer["either_order_group"] else ""
        flow.lines([f"{number:<4}{answer['raw']}{note}"], questions=[number], part=(number - 1) // 10 + 1, gap=0)
    return flow.pages


def transcript_pages(transcripts):
    flow = Flow("transcript")
    for part in transcripts["parts"]:
        number = part["number"]
        flow.cursor = BODY_BOTTOM + 1
        flow.lines([f"TRANSCRIPT PART {number}"], scale=5, part=number, gap=8)
        for sentence in part["sentences"]:
            label = "Narrator" if sentence["speaker"] == "narrator" else sentence["speaker"]
            lines = wrap(sentence["text"], f"{label}: ", "    ")
            evidence = sentence["evidence_for"]
            margin = "(" + ",".join(str(q) for q in evidence) + ")" if evidence else None
            flow.lines(
                lines,
                questions=evidence,
                part=number,
                underline=bool(evidence),
                margin=margin,
                gap=10,
            )
    return flow.pages


def cover_page():
    page = Page("cover")
    page.ops.append(("text", centred(HEADER_TEXT, 5), 500, HEADER_TEXT, 5))
    page.ops.append(("text", centred("LISTENING", 5), 620, "LISTENING", 5))
    note = "This is an AI-written test for software checks."
    page.ops.append(("text", centred(note), 800, note, 3))
    return page


def insert_page(rng):
    page = Page("insert")
    for y, text, scale in ((300, "ADVERTISEMENT", 5), (420, "Scan for more practice (not a real link)", 3)):
        page.ops.append(("text", centred(text, scale), y, text, scale))
    modules = 21
    size = 14
    left = (WIDTH - modules * size) // 2
    top = 560
    cells = set()
    for row in range(modules):
        for column in range(modules):
            finder = any(
                r0 <= row < r0 + 7 and c0 <= column < c0 + 7
                for r0, c0 in ((0, 0), (0, modules - 7), (modules - 7, 0))
            )
            if not finder and rng.random() < 0.5:
                cells.add((row, column))
    for r0, c0 in ((0, 0), (0, modules - 7), (modules - 7, 0)):
        for r in range(7):
            for c in range(7):
                ring = r in (0, 6) or c in (0, 6) or (2 <= r <= 4 and 2 <= c <= 4)
                if ring:
                    cells.add((r0 + r, c0 + c))
    for row, column in sorted(cells):
        page.ops.append(("fill", left + column * size, top + row * size, size, size))
    return page


def layout_pages(test, answers, transcripts):
    """Return all pages in book order with printed numbers and quality set."""
    rng = random.Random(2026)
    pages = [cover_page()]
    for part in range(1, 5):
        pages.extend(question_pages(test, part))
        if part == INSERT_AFTER_PART:
            pages.append(insert_page(rng))
    pages.extend(answer_pages(answers))
    pages.extend(transcript_pages(transcripts))
    printed = 3
    for index, page in enumerate(pages, start=1):
        page.pdf_page = index
        if page.kind in ("cover", "insert"):
            continue
        page.printed_number = printed
        printed += 1
        page.ops.append(("text", MARGIN_X, HEADER_Y, HEADER_TEXT, SCALE))
        page.ops.append(("line", MARGIN_X, HEADER_Y + 32, WIDTH - MARGIN_X, HEADER_Y + 32, False))
        number = str(page.printed_number)
        page.ops.append(("text", centred(number), FOOTER_Y, number, SCALE))
        if page.kind == "answers":
            page.parts = sorted({(q - 1) // 10 + 1 for q in page.questions})
        page.parts.sort()
        page.questions.sort()
    faded = next(p for p in pages if p.kind == "transcript" and FADED_PART in p.parts)
    faded.quality = "faded"
    return pages


def render(page):
    look = FADED if page.quality == "faded" else NORMAL
    canvas = Canvas(look["paper"], look["ink"])
    for op in page.ops:
        kind = op[0]
        if kind == "text":
            canvas.text(op[1], op[2], op[3], op[4])
        elif kind == "fill":
            canvas.fill(op[1], op[2], op[3], op[4])
        elif kind == "line":
            canvas.line(op[1], op[2], op[3], op[4])
        else:
            _draw_shape(canvas, *op[1:])
    rng = random.Random(1000 + page.pdf_page)
    canvas.shear(rng.uniform(-MAX_SKEW_DEGREES, MAX_SKEW_DEGREES))
    canvas.speckle(rng, SPECKLES)
    page.pixels = canvas.pixels()
    return page.pixels


def _draw_shape(canvas, shape, left, top, width, height):
    def px(x):
        return left + round(x * width / 100)

    def py(y):
        return top + round(y * height / 100)

    kind = shape["shape"]
    if kind == "rect":
        canvas.rect(px(shape["x"]), py(shape["y"]), round(shape["w"] * width / 100), round(shape["h"] * height / 100))
    elif kind == "line":
        a = (px(shape["x1"]), py(shape["y1"]), px(shape["x2"]), py(shape["y2"]))
        canvas.arrow(*a) if shape.get("arrow") else canvas.line(*a)
    else:
        text = shape["text"]
        scale = shape.get("scale", SCALE)
        x = px(shape["x"]) - len(text) * 6 * scale // 2
        canvas.text(x, py(shape["y"]) - 7 * scale // 2, text, scale)


def pages_json(pages):
    return {
        "pages": [
            {
                "pdf_page": p.pdf_page,
                "printed_number": p.printed_number,
                "kind": p.kind,
                "quality": p.quality,
                "parts": p.parts,
                "questions": p.questions,
            }
            for p in pages
        ]
    }


def write_pdf(pages, path):
    """Write one full-page grey image per page; there is no font and no text operator."""
    objects = {}
    kids = []
    for index, page in enumerate(pages):
        base = 3 + 3 * index
        kids.append(f"{base} 0 R")
        data = zlib.compress(page.pixels, 6)
        objects[base] = (
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {MEDIA_BOX[0]} {MEDIA_BOX[1]}] "
            f"/Resources << /XObject << /Im0 {base + 1} 0 R >> >> /Contents {base + 2} 0 R >>"
        ).encode("ascii")
        objects[base + 1] = (
            f"<< /Type /XObject /Subtype /Image /Width {WIDTH} /Height {HEIGHT} "
            f"/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {len(data)} >>\n"
            "stream\n"
        ).encode("ascii") + data + b"\nendstream"
        content = f"q\n{MEDIA_BOX[0]} 0 0 {MEDIA_BOX[1]} 0 0 cm\n/Im0 Do\nQ\n".encode("ascii")
        objects[base + 2] = (
            f"<< /Length {len(content)} >>\nstream\n".encode("ascii") + content + b"endstream"
        )
    objects[1] = b"<< /Type /Catalog /Pages 2 0 R >>"
    objects[2] = f"<< /Type /Pages /Kids [{' '.join(kids)}] /Count {len(pages)} >>".encode("ascii")
    out = bytearray(b"%PDF-1.4\n")
    offsets = {}
    for number in sorted(objects):
        offsets[number] = len(out)
        out += f"{number} 0 obj\n".encode("ascii") + objects[number] + b"\nendobj\n"
    xref = len(out)
    size = max(objects) + 1
    out += f"xref\n0 {size}\n".encode("ascii") + b"0000000000 65535 f \n"
    for number in range(1, size):
        out += f"{offsets[number]:010d} 00000 n \n".encode("ascii")
    out += f"trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode("ascii")
    path.write_bytes(bytes(out))
