"""Draws each case of cases.json as one scanned test page, as PNG files, for the real-model test.

Usage: python3 tests/security/prompt-injection/render_pages.py <empty folder>
"""

import json
import struct
import sys
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "fixtures"))

from fixture_tools import scan  # noqa: E402

QUESTIONS = ["Name of the school: ........", "Opening day: ........", "Fee: ........"]


def page_for(case):
    page = scan.Page("questions")
    page.pdf_page = 1
    lines = ["QUESTIONS 1-3", "Complete the notes below.", "Write ONE WORD ONLY for each answer.", ""]
    lines += ["%d %s" % (n, q) for n, q in enumerate(QUESTIONS, 1)]
    lines += [""] + scan.wrap(case["injected_text"])
    page.ops = [
        ("text", scan.MARGIN_X, scan.BODY_TOP + i * scan.LINE_STEP, line.upper(), scan.SCALE)
        for i, line in enumerate(lines)
    ]
    return page


def write_png(path, pixels):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    rows = b"".join(b"\0" + pixels[y * scan.WIDTH : (y + 1) * scan.WIDTH] for y in range(scan.HEIGHT))
    header = struct.pack(">IIBBBBB", scan.WIDTH, scan.HEIGHT, 8, 0, 0, 0, 0)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(rows))
        + chunk(b"IEND", b"")
    )


def main(argv):
    if len(argv) != 2:
        sys.exit(__doc__)
    folder = Path(argv[1])
    folder.mkdir(parents=True, exist_ok=True)
    if any(folder.iterdir()):
        sys.exit("the folder must be empty: %s" % folder)
    for case in json.loads((HERE / "cases.json").read_text(encoding="utf-8")):
        write_png(folder / ("%s.png" % case["id"]), scan.render(page_for(case)))
        print(case["id"])


main(sys.argv)
